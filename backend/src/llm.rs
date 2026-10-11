//! Types for the LLM analysis layer — the contract between the engine's output
//! and the language model's explanation.
//!
//! The `LlmProvider` trait and concrete providers come later; these are the
//! request/response types they move.

pub mod claude;
pub mod google;
pub mod mock;
pub mod openai;
pub mod prompt;
pub mod provider;

use std::future::Future;

use serde::{Deserialize, Serialize};
use shakmaty::Color;

use crate::chess_engine::parser::Score;

/// Input handed to the LLM layer: the position, whose move it is, and the
/// engine's top lines to be explained.
///
/// Assembled server-side and turned into a text prompt (never serialized as
/// JSON), so it needs no serde derives.
#[derive(Debug, Clone)]
pub struct AnalysisRequest {
    pub fen: String,
    pub to_move: Color,
    pub lines: Vec<RequestLine>,
}

/// One line inside an [`AnalysisRequest`] — an engine line in LLM-facing form:
/// the engine's ranking, its evaluation, and the moves in SAN.
///
/// Derived from a parser [`EngineLine`](crate::chess_engine::parser::EngineLine)
/// in `run_analysis`. The moves are SAN, not UCI — the model reasons and writes
/// far better in SAN. `depth` is dropped (engine-confidence detail the model
/// doesn't need) and `multipv` becomes `rank`.
#[derive(Debug, Clone)]
pub struct RequestLine {
    pub rank: u32,          // engine ranking; 1 = best (from multipv)
    pub score: Score,       // evaluation of the position if this line is played
    pub moves: Vec<String>, // SAN
}

/// The raw prose the LLM returns, deserialized from its JSON.
///
/// The model produces *only* language — never moves (moves are the engine's,
/// converted deterministically; see [`AnalysisResponse`]). `line_explanations`
/// holds one entry per engine line, in the same order as the lines given.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LlmExplanation {
    pub summary: String,
    pub line_explanations: Vec<String>,
}

impl LlmExplanation {
    /// The pipeline invariant: a non-empty summary and exactly one non-empty
    /// explanation per engine line. Native structured output (or the prompt) makes
    /// the JSON *well-formed*; this makes it the *right shape* for the specific lines
    /// being explained — a domain check no provider schema can express. Run centrally
    /// (in `run_analysis`) before the prose is zipped with the engine-derived moves.
    pub fn validate(&self, expected_lines: usize) -> anyhow::Result<()> {
        if self.summary.trim().is_empty() {
            anyhow::bail!("provider returned an empty summary");
        }
        if self.line_explanations.len() != expected_lines {
            anyhow::bail!(
                "provider returned {} explanations for {} lines",
                self.line_explanations.len(),
                expected_lines
            );
        }
        if let Some(i) = self
            .line_explanations
            .iter()
            .position(|explanation| explanation.trim().is_empty())
        {
            anyhow::bail!("provider returned an empty explanation for line {}", i + 1);
        }
        Ok(())
    }
}

/// The final analysis sent to the frontend: the LLM's prose combined with
/// engine-derived SAN moves and evaluations.
///
/// The collections are indexed in parallel by line — `line_explanations[i]`,
/// `evals[i]`, and `moves[i]` describe the same line. `evals` are display strings
/// already normalized to White's perspective (e.g. `+0.33`, `White M5`). `moves`
/// is a list of lines, each a list of SAN moves (outer index = line, inner index
/// = move).
#[derive(Debug, Serialize)]
pub struct AnalysisResponse {
    pub summary: String,
    pub line_explanations: Vec<String>,
    pub evals: Vec<String>,
    pub moves: Vec<Vec<String>>,
}

/// A pluggable LLM backend: turn a structured [`AnalysisRequest`] into an
/// [`LlmExplanation`] — prose only.
///
/// Providers return language, never moves. The engine-derived SAN moves are
/// added downstream (in `run_analysis`), producing the final [`AnalysisResponse`];
/// this keeps chess logic out of every provider.
///
/// Concrete providers (a Claude client, a test mock, later Ollama) each implement
/// this; calling code depends only on the trait, never on which one. The returned
/// future is `Send` so it can run on the multi-threaded server.
pub trait LlmProvider {
    fn analyze(
        &self,
        request: AnalysisRequest,
    ) -> impl Future<Output = anyhow::Result<LlmExplanation>> + Send;
}
