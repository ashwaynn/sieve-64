//! The Anthropic Claude implementation of [`LlmProvider`].
//!
//! Sends the static [`SYSTEM_PROMPT`](prompt::SYSTEM_PROMPT) plus the per-request
//! user prompt to the Messages API over HTTPS (`reqwest`, rustls), then parses the
//! model's JSON reply into an [`LlmExplanation`]. The Anthropic wire types
//! (`AnthropicRequest`/`AnthropicResponse`/…) are the vendor envelope — they live
//! only here and never leak past this module; callers see only the trait.

use std::time::Duration;

use anyhow::{Context, bail};
use serde::{Deserialize, Serialize};

use super::prompt;
use super::{AnalysisRequest, LlmExplanation, LlmProvider};

const ANTHROPIC_MESSAGES_URL: &str = "https://api.anthropic.com/v1/messages";
const ANTHROPIC_VERSION: &str = "2023-06-01";
/// Hard ceiling on generated tokens. Our output is bounded (3–5 sentences per
/// line + a short summary), so this is generous headroom, not a target — the
/// prompt's verbosity budget controls actual length. See `prompt::SYSTEM_PROMPT`.
const MAX_TOKENS: u32 = 2000;
/// Bounds a hung call. A valid response arrives in a few seconds; this only fires
/// on a stuck request, failing cleanly instead of blocking the analysis forever.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(90);

/// A Claude-backed provider. Holds a reused HTTP client plus the API key and model
/// string — both from configuration (env), never hardcoded.
pub struct ClaudeProvider {
    client: reqwest::Client,
    api_key: String,
    model: String,
}

impl ClaudeProvider {
    /// Build the provider. The `reqwest::Client` is constructed once and reused
    /// (connection pooling) with a request timeout applied to every call.
    pub fn new(api_key: String, model: String) -> anyhow::Result<Self> {
        let client = reqwest::Client::builder()
            .timeout(REQUEST_TIMEOUT)
            .build()
            .context("failed to build the HTTP client")?;
        Ok(Self {
            client,
            api_key,
            model,
        })
    }
}

// ---- Anthropic wire types (vendor envelope; never leave this module) ----

#[derive(Serialize)]
struct AnthropicRequest<'a> {
    model: &'a str,
    max_tokens: u32,
    system: &'a str,
    messages: Vec<AnthropicMessage>,
    thinking: ThinkingConfig,
}

#[derive(Serialize)]
struct AnthropicMessage {
    role: &'static str,
    content: String,
}

/// Extended-thinking control. v1 disables it explicitly (`{"type": "disabled"}`)
/// so behaviour is identical across models — some (e.g. Opus 5) default it *on*,
/// which would spend the `max_tokens` budget on reasoning we don't need here (the
/// engine already did the computing; the model only explains).
#[derive(Serialize)]
struct ThinkingConfig {
    #[serde(rename = "type")]
    kind: &'static str,
}

#[derive(Deserialize)]
struct AnthropicResponse {
    content: Vec<ContentBlock>,
    stop_reason: Option<String>,
}

#[derive(Deserialize)]
struct ContentBlock {
    #[serde(rename = "type")]
    kind: String,
    text: Option<String>,
}

impl LlmProvider for ClaudeProvider {
    async fn analyze(&self, request: AnalysisRequest) -> anyhow::Result<LlmExplanation> {
        let body = AnthropicRequest {
            model: &self.model,
            max_tokens: MAX_TOKENS,
            system: prompt::SYSTEM_PROMPT,
            messages: vec![AnthropicMessage {
                role: "user",
                content: prompt::build_user_prompt(&request),
            }],
            thinking: ThinkingConfig { kind: "disabled" },
        };

        let response = self
            .client
            .post(ANTHROPIC_MESSAGES_URL)
            .header("x-api-key", &self.api_key)
            .header("anthropic-version", ANTHROPIC_VERSION)
            .json(&body)
            .send()
            .await
            .context("request to the Claude API failed")?;

        // A non-2xx carries Anthropic's error message in the body — surface it.
        let status = response.status();
        if !status.is_success() {
            let detail = response.text().await.unwrap_or_default();
            bail!("Claude API returned {status}: {detail}");
        }

        let parsed: AnthropicResponse = response
            .json()
            .await
            .context("failed to decode the Claude API response envelope")?;

        // A truncated response can't hold complete JSON; fail clearly here rather
        // than as a confusing parse error below.
        if parsed.stop_reason.as_deref() == Some("max_tokens") {
            bail!("Claude response was truncated (hit max_tokens); raise MAX_TOKENS or shorten the prompt");
        }

        // The answer is the first text block; any non-text blocks are ignored.
        let text = parsed
            .content
            .into_iter()
            .find(|block| block.kind == "text")
            .and_then(|block| block.text)
            .context("Claude response contained no text block")?;

        let cleaned = strip_json_fence(&text);
        serde_json::from_str::<LlmExplanation>(cleaned)
            .with_context(|| format!("Claude response was not the expected JSON: {text}"))
    }
}

/// Strip a Markdown code fence (```` ```json … ``` ````) if the model wrapped its
/// JSON in one despite being asked for raw JSON; otherwise return the trimmed
/// input unchanged. Cheap insurance against a common class of parse failure.
fn strip_json_fence(text: &str) -> &str {
    let trimmed = text.trim();
    let Some(after_open) = trimmed.strip_prefix("```") else {
        return trimmed;
    };
    let after_tag = after_open.strip_prefix("json").unwrap_or(after_open);
    let inner = after_tag.strip_suffix("```").unwrap_or(after_tag);
    inner.trim()
}

#[cfg(test)]
mod tests {
    use super::strip_json_fence;

    #[test]
    fn passes_bare_json_through() {
        assert_eq!(strip_json_fence("{\"a\":1}"), "{\"a\":1}");
        assert_eq!(strip_json_fence("  {\"a\":1}  "), "{\"a\":1}");
    }

    #[test]
    fn strips_fence_with_language_tag() {
        assert_eq!(strip_json_fence("```json\n{\"a\":1}\n```"), "{\"a\":1}");
    }

    #[test]
    fn strips_fence_without_tag() {
        assert_eq!(strip_json_fence("```\n{\"a\":1}\n```"), "{\"a\":1}");
    }
}
