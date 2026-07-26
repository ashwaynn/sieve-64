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
        .expect("analysis should return principal variations");

    // MultiPV=3 was configured at spawn, so the start position yields exactly
    // three ranked lines (proving the round-trip, the config, and aggregation).
    assert_eq!(lines.len(), 3, "expected 3 principal variations");
    assert_eq!(lines[0].multipv, 1);
    assert_eq!(lines[1].multipv, 2);
    assert_eq!(lines[2].multipv, 3);
    for line in &lines {
        assert!(!line.pv.is_empty(), "each line should carry its moves");
    }

    engine
        .shutdown()
        .await
        .expect("engine should shut down cleanly");
}
