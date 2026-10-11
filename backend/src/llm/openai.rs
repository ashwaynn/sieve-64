//! The OpenAI implementation of [`LlmProvider`].
//!
//! Sends the shared [`SYSTEM_PROMPT`](prompt::SYSTEM_PROMPT) plus the per-request
//! user prompt to the Responses API over HTTPS (`reqwest`, rustls), then parses the
//! model's reply into an [`LlmExplanation`]. Two guarantees are pushed onto the API
//! rather than hoped for from the prompt: output is constrained to a **strict JSON
//! schema**, and reasoning runs at a bounded **medium** effort. The OpenAI wire
//! types live only here and never leak past this module; callers see only the trait.

use std::time::Duration;

use anyhow::{Context, bail};
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::prompt;
use super::{AnalysisRequest, LlmExplanation, LlmProvider};

const OPENAI_RESPONSES_URL: &str = "https://api.openai.com/v1/responses";
/// Hard ceiling on generated tokens. On the Responses API, reasoning tokens and the
/// visible answer **share** this budget, so it is sized for medium-effort thinking
/// plus our short JSON answer — not the answer alone. Too low would truncate the
/// response (caught below) before the JSON is complete.
const MAX_OUTPUT_TOKENS: u32 = 16000;
/// Reasoning effort. `medium` keeps latency and cost bounded while still reasoning —
/// the engine already computed the lines; the model only explains them.
const REASONING_EFFORT: &str = "medium";
/// Bounds a hung call. A valid response arrives in a few seconds; this only fires on
/// a stuck request, failing cleanly instead of blocking the analysis forever.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(90);

/// An OpenAI-backed provider. Holds a reused HTTP client plus the API key and model
/// string — both from configuration (env), never hardcoded.
pub struct OpenAiProvider {
    client: reqwest::Client,
    api_key: String,
    model: String,
}

impl OpenAiProvider {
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

// ---- OpenAI wire types (vendor envelope; never leave this module) ----

#[derive(Serialize)]
struct OpenAiRequest<'a> {
    model: &'a str,
    /// System-level guidance (the Responses API's dedicated field for it).
    instructions: &'a str,
    /// The user prompt; a bare string is shorthand for a single user message.
    input: String,
    max_output_tokens: u32,
    reasoning: Reasoning,
    text: TextConfig,
}

#[derive(Serialize)]
struct Reasoning {
    effort: &'static str,
}

#[derive(Serialize)]
struct TextConfig {
    format: TextFormat,
}

/// Structured-output enforcement: the model must emit JSON matching `schema`.
#[derive(Serialize)]
struct TextFormat {
    #[serde(rename = "type")]
    kind: &'static str,
    name: &'static str,
    strict: bool,
    schema: serde_json::Value,
}

#[derive(Deserialize)]
struct OpenAiResponse {
    status: Option<String>,
    incomplete_details: Option<IncompleteDetails>,
    output: Vec<OutputItem>,
}

#[derive(Deserialize)]
struct IncompleteDetails {
    reason: Option<String>,
}

#[derive(Deserialize)]
struct OutputItem {
    #[serde(rename = "type")]
    kind: String,
    /// Present on `message` items; a `reasoning` item carries none.
    #[serde(default)]
    content: Vec<ContentPart>,
}

#[derive(Deserialize)]
struct ContentPart {
    #[serde(rename = "type")]
    kind: String,
    text: Option<String>,
    refusal: Option<String>,
}

impl LlmProvider for OpenAiProvider {
    async fn analyze(&self, request: AnalysisRequest) -> anyhow::Result<LlmExplanation> {
        let body = OpenAiRequest {
            model: &self.model,
            instructions: prompt::SYSTEM_PROMPT,
            input: prompt::build_user_prompt(&request),
            max_output_tokens: MAX_OUTPUT_TOKENS,
            reasoning: Reasoning {
                effort: REASONING_EFFORT,
            },
            text: TextConfig {
                format: TextFormat {
                    kind: "json_schema",
                    name: "chess_analysis",
                    strict: true,
                    schema: explanation_schema(),
                },
            },
        };

        let response = self
            .client
            .post(OPENAI_RESPONSES_URL)
            .bearer_auth(&self.api_key)
            .json(&body)
            .send()
            .await
            .context("request to the OpenAI API failed")?;

        // A non-2xx carries OpenAI's error message in the body — surface it.
        let status = response.status();
        if !status.is_success() {
            let detail = response.text().await.unwrap_or_default();
            bail!("OpenAI API returned {status}: {detail}");
        }

        let parsed: OpenAiResponse = response
            .json()
            .await
            .context("failed to decode the OpenAI API response envelope")?;

        // A truncated response can't hold complete JSON; fail clearly here rather
        // than as a confusing parse error below.
        if parsed.status.as_deref() == Some("incomplete") {
            let reason = parsed
                .incomplete_details
                .and_then(|d| d.reason)
                .unwrap_or_default();
            bail!(
                "OpenAI response was truncated (status incomplete: {reason}); \
                 raise MAX_OUTPUT_TOKENS or lower reasoning effort"
            );
        }

        // The answer is the `output_text` of the message item; any reasoning item is
        // skipped, and a refusal surfaces as an explicit error rather than a parse
        // failure on empty text.
        let mut answer: Option<String> = None;
        for item in parsed.output {
            if item.kind != "message" {
                continue;
            }
            for part in item.content {
                match part.kind.as_str() {
                    "output_text" => {
                        if let Some(text) = part.text {
                            answer = Some(text);
                        }
                    }
                    "refusal" => {
                        let refusal = part.refusal.unwrap_or_default();
                        bail!("OpenAI refused to answer: {refusal}");
                    }
                    _ => {}
                }
            }
        }
        let text = answer.context("OpenAI response contained no output_text")?;

        serde_json::from_str::<LlmExplanation>(&text)
            .with_context(|| format!("OpenAI response was not the expected JSON: {text}"))
    }
}

/// The JSON schema the model's output must satisfy — the wire form of
/// [`LlmExplanation`]. `strict` mode requires every property listed in `required`
/// and `additionalProperties: false`, so the model cannot add or omit fields.
fn explanation_schema() -> serde_json::Value {
    json!({
        "type": "object",
        "properties": {
            "summary": { "type": "string" },
            "line_explanations": {
                "type": "array",
                "items": { "type": "string" }
            }
        },
        "required": ["summary", "line_explanations"],
        "additionalProperties": false
    })
}
