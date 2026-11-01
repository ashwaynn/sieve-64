//! Sieve 64 backend server: a persistent engine behind an HTTP API.
//!
//! One engine process is kept alive for the server's lifetime (spawning per
//! request is expensive and the UCI protocol is stateful), and access to it is
//! serialized with an async mutex, since a single engine can run only one
//! analysis at a time.

use std::path::Path;
use std::sync::Arc;

use anyhow::Context;
use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use tokio::net::TcpListener;
use tokio::sync::Mutex;
use tokio::time::{timeout, Duration};

use sieve_64::analysis::run_analysis;
use sieve_64::chess_engine::Engine;
use sieve_64::config::{Config, ProviderCredentials};
use sieve_64::llm::claude::ClaudeProvider;
use sieve_64::llm::google::GoogleProvider;
use sieve_64::llm::openai::OpenAiProvider;
use sieve_64::llm::provider::Provider;
use sieve_64::llm::AnalysisResponse;
use sieve_64::notation::validate_fen;

/// Shared server state: the one engine, behind an async mutex so concurrent
/// requests take turns (serialized access) instead of corrupting UCI state, plus
/// the registry of configured LLM backends.
#[derive(Clone)]
struct AppState {
    engine: Arc<Mutex<Engine>>,
    /// The engine binary path, kept so a wedged engine can be respawned in place.
    engine_path: Arc<Path>,
    /// Every provider+model backend built at startup; a request names which to use.
    registry: Arc<Registry>,
}

/// One configured backend: a provider+model pair and its built client. `provider`
/// is the wire id (`"claude"`/`"openai"`/`"google"`) a request and the dropdown use.
struct Combo {
    provider: &'static str,
    model: String,
    backend: Provider,
}

/// Every provider+model combination available this run, plus the optional default.
/// `Config::from_env` has already guaranteed at least one provider is configured,
/// so `combos` is never empty.
struct Registry {
    combos: Vec<Combo>,
    /// Index into `combos` of the operator-chosen default, when one is configured.
    default: Option<usize>,
}

impl Registry {
    /// Resolve an untrusted (provider, model) pair to its backend. A miss on either
    /// field returns `None`, so the caller answers with a single generic error that
    /// never reveals which combinations this server actually holds.
    fn select(&self, provider: &str, model: &str) -> Option<&Provider> {
        self.combos
            .iter()
            .find(|combo| combo.provider == provider && combo.model == model)
            .map(|combo| &combo.backend)
    }
}

/// Append one combo per configured model for a provider, sharing the one HTTP
/// client. A `None` (unconfigured provider) adds nothing. `build` wraps the
/// concrete client in the right `Provider` variant.
fn add_provider(
    combos: &mut Vec<Combo>,
    credentials: Option<ProviderCredentials>,
    provider: &'static str,
    http: &reqwest::Client,
    build: impl Fn(reqwest::Client, String, String) -> Provider,
) {
    if let Some(credentials) = credentials {
        for model in credentials.models {
            let backend = build(http.clone(), credentials.api_key.clone(), model.clone());
            combos.push(Combo {
                provider,
                model,
                backend,
            });
        }
    }
}

/// Build the registry from the loaded config and the shared HTTP client. Fails if a
/// configured default selection names a provider+model that isn't actually built.
fn build_registry(config: Config, http: reqwest::Client) -> anyhow::Result<Registry> {
    let mut combos = Vec::new();
    add_provider(&mut combos, config.anthropic, "claude", &http, |client, key, model| {
        Provider::Claude(ClaudeProvider::new(client, key, model))
    });
    add_provider(&mut combos, config.openai, "openai", &http, |client, key, model| {
        Provider::OpenAi(OpenAiProvider::new(client, key, model))
    });
    add_provider(&mut combos, config.google, "google", &http, |client, key, model| {
        Provider::Google(GoogleProvider::new(client, key, model))
    });

    // Resolve the optional default to an index, failing fast if it names a combo
    // that was not configured (a likely typo in SIEVE64_DEFAULT_MODEL).
    let default = match config.default_selection {
        Some(selection) => Some(
            combos
                .iter()
                .position(|combo| {
                    combo.provider == selection.provider.as_str() && combo.model == selection.model
                })
                .with_context(|| {
                    format!(
                        "SIEVE64_DEFAULT_MODEL names {}:{}, which is not a configured provider+model",
                        selection.provider, selection.model
                    )
                })?,
        ),
        None => None,
    };

    Ok(Registry { combos, default })
}

/// The request body from the frontend: the position to analyze and which backend
/// should explain it. All fields are untrusted and validated in the handler.
#[derive(Deserialize)]
struct AnalyzeRequest {
    fen: String,
    provider: String,
    model: String,
}

/// The reply to `GET /providers`: the configured backends grouped by provider, plus
/// the default selection (or `null`) for the UI to pre-select.
#[derive(Serialize)]
struct ProvidersResponse {
    default: Option<Selection>,
    providers: Vec<ProviderInfo>,
}

/// A provider+model pair identifying the default selection.
#[derive(Serialize)]
struct Selection {
    provider: &'static str,
    model: String,
}

/// One provider's entry in the listing: its wire id, a display name, and its models.
#[derive(Serialize)]
struct ProviderInfo {
    id: &'static str,
    name: &'static str,
    models: Vec<String>,
}

/// The only `Host` values a legitimate request can carry: the server binds to
/// loopback, so it is always addressed as one of these. Rejecting anything else
/// defeats DNS rebinding — a browser attacker can make a site resolve to the
/// loopback IP, but cannot forge the `Host` header (it is a forbidden header for
/// page scripts), so its request still names the attacker's domain and is refused.
const ALLOWED_HOSTS: [&str; 2] = ["127.0.0.1:8080", "localhost:8080"];

/// Ceiling on one engine search. A `go depth 20` on a validated FEN returns well
/// within this; the timeout only fires if the engine wedges, so we treat firing as
/// "the engine is broken" and respawn it.
const ENGINE_TIMEOUT: Duration = Duration::from_secs(60);

/// Bounds a hung LLM call on the one shared client. A valid response arrives in a
/// few seconds; this only fires on a stuck request, failing cleanly instead of
/// blocking the analysis forever.
const LLM_REQUEST_TIMEOUT: Duration = Duration::from_secs(90);

async fn require_local_host(req: Request, next: Next) -> Response {
    let host = req
        .headers()
        .get(axum::http::header::HOST)
        .and_then(|value| value.to_str().ok());
    match host {
        Some(host) if ALLOWED_HOSTS.contains(&host) => next.run(req).await,
        _ => (StatusCode::FORBIDDEN, "forbidden").into_response(),
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let config = Config::from_env()?;
    let engine_path: Arc<Path> = Arc::from(Path::new(&config.engine_path));
    let engine = Engine::spawn(&engine_path).await?;

    // One HTTP client shared across every provider and model: a single connection
    // pool, reused for all upstream calls, with the request timeout applied once.
    let http = reqwest::Client::builder()
        .timeout(LLM_REQUEST_TIMEOUT)
        .build()
        .context("failed to build the shared HTTP client")?;
    let registry = build_registry(config, http)?;

    let state = AppState {
        engine: Arc::new(Mutex::new(engine)),
        engine_path,
        registry: Arc::new(registry),
    };

    let app = Router::new()
        .route("/analyze", post(analyze))
        .route("/providers", get(providers))
        .layer(middleware::from_fn(require_local_host))
        .with_state(state);

    let listener = TcpListener::bind("127.0.0.1:8080").await?;
    println!("Sieve 64 backend listening on http://127.0.0.1:8080");
    axum::serve(listener, app).await?;
    Ok(())
}

/// `GET /providers` — the configured backends (grouped by provider) and the default
/// selection, so the frontend can build its dropdown from what is actually
/// available rather than guessing. Behind the same localhost Host-allowlist as
/// `/analyze`, so it is the intended discovery channel for the local UI.
async fn providers(State(state): State<AppState>) -> Json<ProvidersResponse> {
    let registry = &state.registry;

    let providers = [("claude", "Claude"), ("openai", "OpenAI"), ("google", "Google")]
        .into_iter()
        .filter_map(|(id, name)| {
            let models: Vec<String> = registry
                .combos
                .iter()
                .filter(|combo| combo.provider == id)
                .map(|combo| combo.model.clone())
                .collect();
            (!models.is_empty()).then_some(ProviderInfo { id, name, models })
        })
        .collect();

    let default = registry.default.map(|index| {
        let combo = &registry.combos[index];
        Selection {
            provider: combo.provider,
            model: combo.model.clone(),
        }
    });

    Json(ProvidersResponse { default, providers })
}

/// `POST /analyze` — validate the FEN, resolve the requested backend, run the
/// pipeline (engine + the chosen LLM provider), return the analysis as JSON.
async fn analyze(
    State(state): State<AppState>,
    Json(request): Json<AnalyzeRequest>,
) -> Result<Json<AnalysisResponse>, AppError> {
    // Untrusted input: reject a malformed FEN at the boundary (400) before it
    // ever reaches the engine.
    if !validate_fen(&request.fen) {
        return Err(AppError::bad_request("invalid FEN"));
    }

    // Untrusted input: resolve the requested provider+model against those built at
    // startup, before any engine work. An unknown provider, unknown model, or an
    // unconfigured combination all fail here with one generic 400 that leaks nothing
    // about the configuration.
    let provider = state
        .registry
        .select(&request.provider, &request.model)
        .ok_or_else(|| AppError::bad_request("unknown provider"))?;

    // Hold the engine lock only for the search. The inner scope drops the guard as
    // soon as the lines are in hand, so the provider call inside run_analysis runs
    // lock-free and another request can use the engine while this one waits on the
    // LLM.
    let lines = {
        let mut engine = state.engine.lock().await;
        match timeout(ENGINE_TIMEOUT, engine.analyze(&request.fen)).await {
            // Search finished in time: propagate its result (a genuine engine error
            // still becomes a 500 via `?`).
            Ok(result) => result?,
            // Timed out: the engine is wedged. Discard it and spawn a fresh one in
            // place so the server self-heals, then fail just this request (504).
            Err(_elapsed) => {
                engine.kill().await.ok();
                *engine = Engine::spawn(&state.engine_path)
                    .await
                    .context("failed to respawn engine after a timeout")?;
                return Err(AppError {
                    status: StatusCode::GATEWAY_TIMEOUT,
                    message: "engine analysis timed out".to_string(),
                });
            }
        }
    };
    let response = run_analysis(lines, provider, &request.fen).await?;
    Ok(Json(response))
}

/// Pipeline errors as HTTP responses: a bad FEN is the client's fault (400);
/// anything else (engine or provider failure) is a server error (500).
struct AppError {
    status: StatusCode,
    message: String,
}

impl AppError {
    fn bad_request(message: &str) -> Self {
        Self {
            status: StatusCode::BAD_REQUEST,
            message: message.to_string(),
        }
    }
}

impl From<anyhow::Error> for AppError {
    fn from(err: anyhow::Error) -> Self {
        // Log the full error chain server-side (stderr) for the developer; return
        // only a generic message to the client, so internal detail (upstream API
        // errors, raw model output) never leaks over HTTP. `{err:#}` prints the
        // whole `anyhow` context chain.
        eprintln!("[/analyze] internal error: {err:#}");
        Self {
            status: StatusCode::INTERNAL_SERVER_ERROR,
            message: "internal error during analysis".to_string(),
        }
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        (self.status, self.message).into_response()
    }
}
