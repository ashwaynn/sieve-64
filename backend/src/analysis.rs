//! The analysis pipeline: engine lines in, explained analysis out.
//!
//! This is the boundary between the engine layer and the LLM layer. It takes the
//! engine's already-computed lines, converts their UCI PVs to SAN, asks a provider
//! to explain them, and assembles the final response. It holds no chess rules
//! itself (those live in `notation`), no transport concerns (an HTTP handler calls
//! this), and does not own or lock the engine (the caller runs the search and
//! passes the lines in) — only the orchestration that ties the two halves together.

use crate::chess_engine::parser::{EngineLine, Score};
use crate::llm::{AnalysisRequest, AnalysisResponse, LlmProvider, RequestLine};
use crate::notation::{pv_to_san, side_to_move};

/// Explains a completed engine search: takes the engine's `lines` for `fen`,
/// converts each PV to SAN, asks a provider to explain them, and assembles the
/// response sent to the frontend. The caller runs the engine and passes the lines
/// in, so the engine lock is held only for the search — never across the provider
/// call.
///
/// Generic over the provider so the same pipeline runs against a mock (tests) or
/// a real LLM client — the caller picks; this code never knows which.
pub async fn run_analysis(
    lines: Vec<EngineLine>,
    provider: &impl LlmProvider,
    fen: &str,
) -> anyhow::Result<AnalysisResponse> {
    // Convert each line's PV to SAN once — used by both the prompt and the response.
    let moves: Vec<Vec<String>> = lines
        .iter()
        .map(|line| pv_to_san(fen, &line.pv))
        .collect::<anyhow::Result<_>>()?;

    let to_move = side_to_move(fen)?;

    let request = AnalysisRequest {
        fen: fen.to_owned(),
        to_move,
        lines: lines
            .iter()
            .zip(&moves)
            .map(|(line, san)| RequestLine {
                rank: line.multipv,
                score: line.score,
                moves: san.clone(),
            })
            .collect(),
    };

    let explanation = provider.analyze(request).await?;

    // The provider must return exactly one explanation per line; a mismatch means
    // a malformed response, caught here rather than shipped to the frontend.
    if explanation.line_explanations.len() != moves.len() {
        anyhow::bail!(
            "provider returned {} explanations for {} lines",
            explanation.line_explanations.len(),
            moves.len()
        );
    }

    // Each line's eval as a compact, White-POV display tag for the frontend.
    let evals: Vec<String> = lines
        .iter()
        .map(|line| eval_tag(line.score, to_move.is_white()))
        .collect();

    Ok(AnalysisResponse {
        summary: explanation.summary,
        line_explanations: explanation.line_explanations,
        evals,
        moves,
    })
}

/// Format an engine score as a compact tag for the frontend, normalized to
/// White's perspective: centipawns as signed pawns (`+0.33`), a forced mate as
/// the delivering side plus the move count (`White M5` / `Black M5`).
fn eval_tag(score: Score, white_to_move: bool) -> String {
    match score.white_pov(white_to_move) {
        Score::Centipawns(cp) => format!("{:+.2}", f64::from(cp) / 100.0),
        Score::Mate(n) if n >= 0 => format!("White M{n}"),
        Score::Mate(n) => format!("Black M{}", n.saturating_neg()),
    }
}
