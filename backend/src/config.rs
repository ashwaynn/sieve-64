//! Runtime configuration, loaded once from the environment at startup.
//!
//! The secret (API key) and the model string come from the environment — never
//! hardcoded, never committed. There is no config-file crate: `std::env` is
//! enough for a localhost app, so the developer exports these (or sources a local
//! `.env`) before launching the server.

use anyhow::Context;

/// The model used when `LLM_MODEL` is unset. A concrete default keeps the common
/// case zero-config while letting the environment override it per run.
const DEFAULT_MODEL: &str = "claude-opus-5";

/// Everything the server needs at startup: where the engine binary lives, and the
/// credentials + model for the LLM provider.
pub struct Config {
    pub engine_path: String,
    pub api_key: String,
    pub model: String,
}

impl Config {
    /// Read the configuration from the environment. The engine path and API key are
    /// required (a clear error names a missing one); the model falls back to
    /// [`DEFAULT_MODEL`].
    pub fn from_env() -> anyhow::Result<Self> {
        Ok(Self {
            engine_path: require("SIEVE64_ENGINE_PATH")?,
            api_key: require("ANTHROPIC_API_KEY")?,
            model: std::env::var("LLM_MODEL").unwrap_or_else(|_| DEFAULT_MODEL.to_string()),
        })
    }
}

/// Read a required environment variable, or fail with a message naming it.
fn require(key: &str) -> anyhow::Result<String> {
    std::env::var(key).with_context(|| format!("missing required environment variable {key}"))
}
