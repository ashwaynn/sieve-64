//! Integration test: drives a real chess-engine binary through the UCI handshake.
//!
//! Requires the engine binary path in the `SIEVE64_ENGINE_PATH` environment
//! variable, e.g.:
//!
//!     SIEVE64_ENGINE_PATH=/path/to/stockfish cargo test --manifest-path backend/Cargo.toml
//!
//! As a `tests/` crate, this sees only the library's public API — the same
//! surface any external consumer would use.

use std::path::PathBuf;

use sieve_64::chess_engine::Engine;

#[tokio::test]
async fn spawn_completes_uci_handshake() {
    let path = PathBuf::from(
        std::env::var("SIEVE64_ENGINE_PATH")
            .expect("set SIEVE64_ENGINE_PATH to the engine binary to run this test"),
    );

    let engine = Engine::spawn(&path)
        .await
        .expect("engine should spawn and answer `uciok`");

    engine
        .shutdown()
        .await
        .expect("engine should shut down cleanly");
}
