//! Types for the LLM analysis layer — the contract between the engine's output
//! and the language model's explanation.
//!
//! The `LlmProvider` trait and concrete providers come later; these are the
//! request/response types they move.

pub mod claude;
pub mod mock;
pub mod prompt;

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
pub struct LlmExplanation {
    pub summary: String,
    pub line_explanations: Vec<String>,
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
