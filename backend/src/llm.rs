//! Types for the LLM analysis layer — the contract between the engine's output
//! and the language model's explanation.
//!
//! The `LlmProvider` trait and concrete providers come later; these are the
//! request/response types they move.

use serde::{Deserialize, Serialize};
use shakmaty::Color;

use crate::chess_engine::parser::EngineLine;

/// Input handed to the LLM layer: the position, whose move it is, and the
/// engine's top lines to be explained.
///
/// Assembled server-side and turned into a text prompt (never serialized as
/// JSON), so it needs no serde derives.
#[derive(Debug, Clone)]
pub struct AnalysisRequest {
    pub fen: String,
    pub to_move: Color,
    pub lines: Vec<EngineLine>,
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
/// engine-derived SAN moves.
///
/// The collections are indexed in parallel by line — `line_explanations[i]` and
/// `moves[i]` describe the same line. `moves` is a list of lines, each a list of
/// SAN moves (outer index = line, inner index = move).
#[derive(Debug, Serialize)]
pub struct AnalysisResponse {
    pub summary: String,
    pub line_explanations: Vec<String>,
    pub moves: Vec<Vec<String>>,
}
