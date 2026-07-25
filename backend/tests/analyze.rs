//! Integration test: drives a real engine through a full analysis of a position.
//!
//! Requires the engine binary path in `SIEVE64_ENGINE_PATH`, e.g.:
//!
//!     SIEVE64_ENGINE_PATH=/path/to/stockfish cargo test --manifest-path backend/Cargo.toml
//!
//! Like `tests/handshake.rs`, this uses only the library's public API.

use std::path::PathBuf;

use sieve_64::chess_engine::Engine;

#[tokio::test]
async fn analyze_start_position_returns_multipv_lines() {
    let path = PathBuf::from(
        std::env::var("SIEVE64_ENGINE_PATH")
            .expect("set SIEVE64_ENGINE_PATH to the engine binary to run this test"),
    );

    let mut engine = Engine::spawn(&path)
        .await
        .expect("engine should spawn, handshake, and configure");

    let lines = engine
        .analyze("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1")
        .await
        .expect("analysis should return engine output");

    assert!(!lines.is_empty(), "expected engine `info` lines");
    // MultiPV=3 was configured at spawn, so the engine reports three principal
    // variations; a `multipv 3` line confirms both the analysis round-trip and
    // that the option took effect.
    assert!(
        lines.iter().any(|line| line.contains("multipv 3")),
        "expected a `multipv 3` line, got:\n{}",
        lines.join("\n")
    );

    engine
        .shutdown()
        .await
        .expect("engine should shut down cleanly");
}
