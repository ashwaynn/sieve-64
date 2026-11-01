//! Runtime configuration, loaded once from the environment at startup.
//!
//! Secrets (API keys) and model lists come from the environment — never
//! hardcoded, never committed. There is no config-file crate: `std::env` is
//! enough for a localhost app, so the developer exports these (or sources a local
//! `.env`) before launching the server.
//!
//! All three LLM providers are optional and treated identically: a provider is
//! usable only when its API key is present *and* its `*_MODELS` list names at
//! least one model. The server requires at least one usable provider to start, but
//! favours none. An optional default selection pre-picks a provider+model for the
//! UI — the startup wiring validates it names a real combo.

use anyhow::{bail, Context};

/// Optional variable naming the pre-selected provider+model, formatted
/// `provider:model` (e.g. `openai:gpt-6-astra`).
const DEFAULT_SELECTION_VAR: &str = "SIEVE64_DEFAULT_MODEL";

/// An API key plus the models offered for a single LLM provider. `models` is always
/// non-empty when the provider is present — a key with no models is a configuration
/// error, not a model-less provider.
pub struct ProviderCredentials {
    pub api_key: String,
    pub models: Vec<String>,
}

/// A pre-selected provider+model for the UI to highlight by default. The provider
/// id is raw text from configuration; `Config` does not check that it names an
/// available combo — the startup wiring does, so it can fail fast against the
/// providers actually built.
pub struct DefaultSelection {
    pub provider: String,
    pub model: String,
}

/// Everything the server needs at startup: where the engine binary lives, the
/// credentials + models for each LLM provider the environment supplied, and an
/// optional default selection. Every provider is optional; `from_env` guarantees
/// at least one is `Some`.
pub struct Config {
    pub engine_path: String,
    pub anthropic: Option<ProviderCredentials>,
    pub openai: Option<ProviderCredentials>,
    pub google: Option<ProviderCredentials>,
    pub default_selection: Option<DefaultSelection>,
}

impl Config {
    /// Read the configuration from the environment. The engine path is required; a
    /// provider is configured only when its API key is present, and it must then
    /// list at least one model in its `*_MODELS` variable. Fails if no provider is
    /// configured, if a present provider lists no models, or if the default
    /// selection is present but malformed.
    pub fn from_env() -> anyhow::Result<Self> {
        let config = Self {
            engine_path: require("SIEVE64_ENGINE_PATH")?,
            anthropic: optional_provider("ANTHROPIC_API_KEY", "ANTHROPIC_MODELS")?,
            openai: optional_provider("OPENAI_API_KEY", "OPENAI_MODELS")?,
            google: optional_provider("GOOGLE_API_KEY", "GOOGLE_MODELS")?,
            default_selection: parse_default_selection()?,
        };

        if config.anthropic.is_none() && config.openai.is_none() && config.google.is_none() {
            bail!(
                "no LLM provider configured: set at least one of \
                 ANTHROPIC_API_KEY, OPENAI_API_KEY, or GOOGLE_API_KEY (with its models)"
            );
        }

        Ok(config)
    }
}

/// Read a required environment variable, or fail with a message naming it.
fn require(key: &str) -> anyhow::Result<String> {
    std::env::var(key).with_context(|| format!("missing required environment variable {key}"))
}

/// Parse a `*_MODELS` list: comma-separated, each entry trimmed, blanks dropped.
/// May be empty (variable unset or all-blank) — the caller decides what that means.
fn parse_models(models_var: &str) -> Vec<String> {
    std::env::var(models_var)
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Build a provider's credentials when its API key is present. A present key with an
/// empty model list is a configuration error (fail fast) rather than a silently
/// dropped provider; an absent key simply means the provider is off (`None`).
fn optional_provider(
    key_var: &str,
    models_var: &str,
) -> anyhow::Result<Option<ProviderCredentials>> {
    let api_key = match std::env::var(key_var) {
        Ok(api_key) => api_key,
        Err(_) => return Ok(None),
    };

    let models = parse_models(models_var);
    if models.is_empty() {
        bail!("{key_var} is set but {models_var} lists no models; add at least one model to {models_var} or unset {key_var}");
    }

    Ok(Some(ProviderCredentials { api_key, models }))
}

/// Parse the optional default-selection variable (`provider:model`). Absent → None.
/// Present but not `provider:model` with both halves non-empty → an error, so a typo
/// fails fast rather than silently selecting nothing.
fn parse_default_selection() -> anyhow::Result<Option<DefaultSelection>> {
    let raw = match std::env::var(DEFAULT_SELECTION_VAR) {
        Ok(value) => value,
        Err(_) => return Ok(None),
    };

    let (provider, model) = raw
        .split_once(':')
        .with_context(|| format!("{DEFAULT_SELECTION_VAR} must be formatted provider:model"))?;
    let provider = provider.trim().to_lowercase();
    let model = model.trim();
    if provider.is_empty() || model.is_empty() {
        bail!("{DEFAULT_SELECTION_VAR} must be formatted provider:model (both parts non-empty)");
    }

    Ok(Some(DefaultSelection {
        provider,
        model: model.to_string(),
    }))
}
