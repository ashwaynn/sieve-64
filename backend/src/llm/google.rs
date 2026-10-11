//! The Google Gemini implementation of [`LlmProvider`].
//!
//! Sends the shared [`SYSTEM_PROMPT`](prompt::SYSTEM_PROMPT) plus the per-request
//! user prompt to the classic `generateContent` endpoint over HTTPS (`reqwest`,
//! rustls), then parses the model's reply into an [`LlmExplanation`]. As with the
//! OpenAI provider, output is constrained to a JSON schema and reasoning runs at a
//! bounded **medium** level — pushed onto the API, not hoped for from the prompt.
//! The Gemini wire types live only here and never leak past this module.

use std::time::Duration;

use anyhow::{Context, bail};
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::prompt;
use super::{AnalysisRequest, LlmExplanation, LlmProvider};

/// Model id is appended as `{base}/{model}:generateContent`.
const GEMINI_API_BASE: &str = "https://generativelanguage.googleapis.com/v1beta/models";
/// Gemini authenticates with the API key in this (non-standard) header rather than
/// a bearer token or a URL query parameter — keeps the key out of the request line.
const API_KEY_HEADER: &str = "x-goog-api-key";
/// Hard ceiling on generated tokens, sized for medium-level thinking plus our short
/// JSON answer. Too low risks a truncated (`finishReason == "MAX_TOKENS"`) reply
/// before the JSON is complete — caught below.
const MAX_OUTPUT_TOKENS: u32 = 16000;
/// Reasoning depth. `medium` bounds latency and cost while still reasoning — the
/// engine already computed the lines; the model only explains them.
const THINKING_LEVEL: &str = "medium";
/// Bounds a hung call. A valid response arrives in a few seconds; this only fires on
/// a stuck request, failing cleanly instead of blocking the analysis forever.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(90);

/// A Gemini-backed provider. Holds a reused HTTP client plus the API key and model
/// string — both from configuration (env), never hardcoded.
pub struct GoogleProvider {
    client: reqwest::Client,
    api_key: String,
    model: String,
}

impl GoogleProvider {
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

// ---- Gemini wire types (vendor envelope; never leave this module) ----
// REST uses camelCase field names; `rename_all` maps them to idiomatic Rust names.

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct GoogleRequest {
    system_instruction: Content,
    contents: Vec<Content>,
    generation_config: GenerationConfig,
}

#[derive(Serialize)]
struct Content {
    /// Omitted for `systemInstruction` (which takes no role); `"user"` for the prompt.
    #[serde(skip_serializing_if = "Option::is_none")]
    role: Option<&'static str>,
    parts: Vec<Part>,
}

#[derive(Serialize)]
struct Part {
    text: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct GenerationConfig {
    response_mime_type: &'static str,
    response_schema: serde_json::Value,
    thinking_config: ThinkingConfig,
    max_output_tokens: u32,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ThinkingConfig {
    thinking_level: &'static str,
}

#[derive(Deserialize)]
struct GoogleResponse {
    #[serde(default)]
    candidates: Vec<Candidate>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Candidate {
    content: Option<ContentOut>,
    finish_reason: Option<String>,
}

#[derive(Deserialize)]
struct ContentOut {
    #[serde(default)]
    parts: Vec<PartOut>,
}

#[derive(Deserialize)]
struct PartOut {
    text: Option<String>,
    /// `true` marks an internal reasoning part; such a part is skipped when present.
    thought: Option<bool>,
}

impl LlmProvider for GoogleProvider {
    async fn analyze(&self, request: AnalysisRequest) -> anyhow::Result<LlmExplanation> {
        let body = GoogleRequest {
            system_instruction: Content {
                role: None,
                parts: vec![Part {
                    text: prompt::SYSTEM_PROMPT.to_string(),
                }],
            },
            contents: vec![Content {
                role: Some("user"),
                parts: vec![Part {
                    text: prompt::build_user_prompt(&request),
                }],
            }],
            generation_config: GenerationConfig {
                response_mime_type: "application/json",
                response_schema: explanation_schema(),
                thinking_config: ThinkingConfig {
                    thinking_level: THINKING_LEVEL,
                },
                max_output_tokens: MAX_OUTPUT_TOKENS,
            },
        };

        let url = format!("{GEMINI_API_BASE}/{}:generateContent", self.model);
        let response = self
            .client
            .post(&url)
            .header(API_KEY_HEADER, &self.api_key)
            .json(&body)
            .send()
            .await
            .context("request to the Gemini API failed")?;

        // A non-2xx carries Gemini's error message in the body — surface it.
        let status = response.status();
        if !status.is_success() {
            let detail = response.text().await.unwrap_or_default();
            bail!("Gemini API returned {status}: {detail}");
        }

        let parsed: GoogleResponse = response
            .json()
            .await
            .context("failed to decode the Gemini API response envelope")?;

        // Empty candidates means the prompt itself was blocked (safety/recitation);
        // there is no answer to parse.
        let candidate = parsed
            .candidates
            .into_iter()
            .next()
            .context("Gemini response contained no candidates (prompt may have been blocked)")?;

        // A truncated response can't hold complete JSON; fail clearly here rather
        // than as a confusing parse error below.
        if candidate.finish_reason.as_deref() == Some("MAX_TOKENS") {
            bail!(
                "Gemini response was truncated (finishReason MAX_TOKENS); \
                 raise MAX_OUTPUT_TOKENS or lower the thinking level"
            );
        }

        // The answer is the first non-thought text part; a missing text part (e.g. a
        // safety stop) surfaces with its finish reason rather than an empty parse.
        let finish_reason = candidate.finish_reason;
        let text = candidate
            .content
            .map(|c| c.parts)
            .unwrap_or_default()
            .into_iter()
            .filter(|part| part.thought != Some(true))
            .find_map(|part| part.text)
            .with_context(|| {
                format!("Gemini response contained no text part (finishReason {finish_reason:?})")
            })?;

        serde_json::from_str::<LlmExplanation>(&text)
            .with_context(|| format!("Gemini response was not the expected JSON: {text}"))
    }
}

/// The schema the model's output must satisfy — the wire form of [`LlmExplanation`].
/// Gemini's `responseSchema` uses the OpenAPI-subset `Type` enum (uppercase
/// `OBJECT`/`STRING`/`ARRAY`) and has no `additionalProperties`, so this literal
/// differs in dialect from the OpenAI provider's JSON Schema while describing the
/// same shape.
fn explanation_schema() -> serde_json::Value {
    json!({
        "type": "OBJECT",
        "properties": {
            "summary": { "type": "STRING" },
            "line_explanations": {
                "type": "ARRAY",
                "items": { "type": "STRING" }
            }
        },
        "required": ["summary", "line_explanations"]
    })
}
