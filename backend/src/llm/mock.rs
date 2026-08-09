//! A canned [`LlmProvider`] for exercising the analysis pipeline without a
//! network call, API key, or real model.
//!
//! It ignores the request's content and returns a fixed [`LlmExplanation`] sized
//! to the number of engine lines it was given — one explanation per line, in
//! order — so the pipeline's line-by-line assembly can be tested deterministically.

use crate::llm::{AnalysisRequest, LlmExplanation, LlmProvider};

/// A provider that returns a fixed explanation. Holds no state.
pub struct MockProvider;

impl LlmProvider for MockProvider {
    async fn analyze(&self, request: AnalysisRequest) -> anyhow::Result<LlmExplanation> {
        let line_explanations = request
            .lines
            .iter()
            .enumerate()
            .map(|(i, _)| format!("Mock explanation for line {}.", i + 1))
            .collect();

        Ok(LlmExplanation {
            summary: "Mock summary comparing the lines.".to_string(),
            line_explanations,
        })
    }
}
