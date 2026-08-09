//! Sieve 64 backend server: a persistent engine behind an HTTP API.
//!
//! One engine process is kept alive for the server's lifetime (spawning per
//! request is expensive and the UCI protocol is stateful), and access to it is
//! serialized with an async mutex, since a single engine can run only one
//! analysis at a time.

use std::env;
use std::path::Path;
use std::sync::Arc;

use anyhow::Context;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use serde::Deserialize;
use tokio::net::TcpListener;
use tokio::sync::Mutex;

use sieve_64::analysis::run_analysis;
use sieve_64::chess_engine::Engine;
use sieve_64::llm::mock::MockProvider;
use sieve_64::llm::AnalysisResponse;
use sieve_64::notation::validate_fen;

/// Shared server state: the one engine, behind an async mutex so concurrent
/// requests take turns (serialized access) instead of corrupting UCI state.
#[derive(Clone)]
struct AppState {
    engine: Arc<Mutex<Engine>>,
}

/// The request body from the frontend — just the position to analyze.
#[derive(Deserialize)]
struct AnalyzeRequest {
    fen: String,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let engine_path = env::var("SIEVE64_ENGINE_PATH")
        .context("set SIEVE64_ENGINE_PATH to the engine binary")?;
    let engine = Engine::spawn(Path::new(&engine_path)).await?;

    let state = AppState {
        engine: Arc::new(Mutex::new(engine)),
    };

    let app = Router::new()
        .route("/analyze", post(analyze))
        .with_state(state);

    let listener = TcpListener::bind("127.0.0.1:8080").await?;
    println!("Sieve 64 backend listening on http://127.0.0.1:8080");
    axum::serve(listener, app).await?;
    Ok(())
}

/// `POST /analyze` — validate the FEN, run the pipeline (mock provider for now),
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

    let mut engine = state.engine.lock().await;
    let response = run_analysis(&mut engine, &MockProvider, &request.fen).await?;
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
        Self {
            status: StatusCode::INTERNAL_SERVER_ERROR,
            message: err.to_string(),
        }
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        (self.status, self.message).into_response()
    }
}
