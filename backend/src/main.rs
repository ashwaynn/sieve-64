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
use axum::routing::post;
use axum::{Json, Router};
use serde::Deserialize;
use tokio::net::TcpListener;
use tokio::sync::Mutex;
use tokio::time::{timeout, Duration};

use sieve_64::analysis::run_analysis;
use sieve_64::chess_engine::Engine;
use sieve_64::config::Config;
use sieve_64::llm::claude::ClaudeProvider;
use sieve_64::llm::google::GoogleProvider;
use sieve_64::llm::openai::OpenAiProvider;
use sieve_64::llm::provider::Provider;
use sieve_64::llm::AnalysisResponse;
use sieve_64::notation::validate_fen;

/// Shared server state: the one engine, behind an async mutex so concurrent
/// requests take turns (serialized access) instead of corrupting UCI state.
#[derive(Clone)]
struct AppState {
    engine: Arc<Mutex<Engine>>,
    /// The engine binary path, kept so a wedged engine can be respawned in place.
    engine_path: Arc<Path>,
    /// Every LLM backend configured at startup; a request names which to use.
    providers: Arc<Providers>,
}

/// The LLM backends available this run — one per provider whose API key was set
/// in the environment. Mirrors `Config`'s three-`Option` shape so no provider is
/// privileged; `Config::from_env` has already guaranteed at least one is present.
struct Providers {
    claude: Option<Provider>,
    openai: Option<Provider>,
    google: Option<Provider>,
}

impl Providers {
    /// Resolve an untrusted provider name from the request to its configured
    /// backend. Returns `None` for both an unrecognized name and a recognized-but-
    /// unconfigured one, so the caller answers both with a single generic error
    /// that never reveals which providers this server holds keys for.
    fn select(&self, name: &str) -> Option<&Provider> {
        match name {
            "claude" => self.claude.as_ref(),
            "openai" => self.openai.as_ref(),
            "google" => self.google.as_ref(),
            _ => None,
        }
    }
}

/// The request body from the frontend: the position to analyze and which LLM
/// backend should explain it. Both fields are untrusted and validated in the
/// handler.
#[derive(Deserialize)]
struct AnalyzeRequest {
    fen: String,
    provider: String,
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
    // Build a client for each provider whose key was configured; the rest stay
    // `None`. Symmetric across providers — none is treated as a default.
    let providers = Providers {
        claude: match config.anthropic {
            Some(c) => Some(Provider::Claude(ClaudeProvider::new(c.api_key, c.model)?)),
            None => None,
        },
        openai: match config.openai {
            Some(c) => Some(Provider::OpenAi(OpenAiProvider::new(c.api_key, c.model)?)),
            None => None,
        },
        google: match config.google {
            Some(c) => Some(Provider::Google(GoogleProvider::new(c.api_key, c.model)?)),
            None => None,
        },
    };

    let state = AppState {
        engine: Arc::new(Mutex::new(engine)),
        engine_path,
        providers: Arc::new(providers),
    };

    let app = Router::new()
        .route("/analyze", post(analyze))
        .layer(middleware::from_fn(require_local_host))
        .with_state(state);

    let listener = TcpListener::bind("127.0.0.1:8080").await?;
    println!("Sieve 64 backend listening on http://127.0.0.1:8080");
    axum::serve(listener, app).await?;
    Ok(())
}

/// `POST /analyze` — validate the FEN, run the pipeline (engine + Claude provider),
/// return the analysis as JSON.
async fn analyze(
    State(state): State<AppState>,
    Json(request): Json<AnalyzeRequest>,
) -> Result<Json<AnalysisResponse>, AppError> {
    // Untrusted input: reject a malformed FEN at the boundary (400) before it
    // ever reaches the engine.
    if !validate_fen(&request.fen) {
        return Err(AppError::bad_request("invalid FEN"));
    }

    // Untrusted input: resolve the requested provider against those configured at
    // startup, before any engine work. An unknown name and an unconfigured provider
    // both fail here with one generic 400 that leaks nothing about the configuration.
    let provider = state
        .providers
        .select(&request.provider)
        .ok_or_else(|| AppError::bad_request("unknown provider"))?;

    // Hold the engine lock only for the search. The inner scope drops the guard as
    // soon as the lines are in hand, so the Claude call inside run_analysis runs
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
