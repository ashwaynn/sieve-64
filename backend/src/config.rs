//! Runtime configuration, loaded once from the environment at startup.
//!
//! Secrets (API keys) and model strings come from the environment — never
//! hardcoded, never committed. There is no config-file crate: `std::env` is
//! enough for a localhost app, so the developer exports these (or sources a local
//! `.env`) before launching the server.
//!
//! All three LLM providers are optional and treated identically: each is
//! configured only when its API key is present. The server requires at least one
//! provider to start, but favours none.

use anyhow::{bail, Context};

/// Per-provider model defaults, used when a provider's `*_MODEL` variable is
/// unset. Each provider defaults only to its own model — no cross-provider
/// fallback — so the common case is zero-config without privileging any provider.
const DEFAULT_ANTHROPIC_MODEL: &str = "claude-opus-5";
const DEFAULT_OPENAI_MODEL: &str = "gpt-6-astra";
const DEFAULT_GOOGLE_MODEL: &str = "gemini-3.1-pro-preview";

/// Credentials plus the chosen model for a single LLM provider.
pub struct ProviderCredentials {
    pub api_key: String,
    pub model: String,
}

/// Everything the server needs at startup: where the engine binary lives, and the
/// credentials + model for each LLM provider that the environment supplied. Every
/// provider is optional; `from_env` guarantees at least one is `Some`.
pub struct Config {
    pub engine_path: String,
    pub anthropic: Option<ProviderCredentials>,
    pub openai: Option<ProviderCredentials>,
    pub google: Option<ProviderCredentials>,
}

impl Config {
    /// Read the configuration from the environment. The engine path is required; a
    /// provider is configured only when its API key is present, and its model falls
    /// back to that provider's default. Fails if no provider is configured at all.
    pub fn from_env() -> anyhow::Result<Self> {
        let config = Self {
            engine_path: require("SIEVE64_ENGINE_PATH")?,
            anthropic: optional_provider("ANTHROPIC_API_KEY", "ANTHROPIC_MODEL", DEFAULT_ANTHROPIC_MODEL),
            openai: optional_provider("OPENAI_API_KEY", "OPENAI_MODEL", DEFAULT_OPENAI_MODEL),
            google: optional_provider("GOOGLE_API_KEY", "GOOGLE_MODEL", DEFAULT_GOOGLE_MODEL),
        };

        if config.anthropic.is_none() && config.openai.is_none() && config.google.is_none() {
            bail!(
                "no LLM provider configured: set at least one of \
                 ANTHROPIC_API_KEY, OPENAI_API_KEY, or GOOGLE_API_KEY"
            );
        }

        Ok(config)
    }
}

/// Read a required environment variable, or fail with a message naming it.
fn require(key: &str) -> anyhow::Result<String> {
    std::env::var(key).with_context(|| format!("missing required environment variable {key}"))
}

/// Read a model override, or fall back to the provider's default.
fn model_or_default(var: &str, default: &str) -> String {
    std::env::var(var).unwrap_or_else(|_| default.to_string())
}

/// Build a provider's credentials only when its API key is present; the model
/// falls back to `default_model` when its variable is unset.
fn optional_provider(key_var: &str, model_var: &str, default_model: &str) -> Option<ProviderCredentials> {
    std::env::var(key_var)
        .ok()
        .map(|api_key| ProviderCredentials {
            api_key,
            model: model_or_default(model_var, default_model),
        })
}
