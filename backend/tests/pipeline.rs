//! Integration test: drives the full analysis pipeline end-to-end with a real
//! engine and a mock provider — proving engine → SAN → provider → response wiring.
//!
//! Requires the engine binary path in `SIEVE64_ENGINE_PATH`.

use std::path::PathBuf;

use sieve_64::analysis::run_analysis;
use sieve_64::chess_engine::Engine;
use sieve_64::llm::mock::MockProvider;

#[tokio::test]
async fn pipeline_start_position_assembles_response() {
    let path = PathBuf::from(
        std::env::var("SIEVE64_ENGINE_PATH")
            .expect("set SIEVE64_ENGINE_PATH to the engine binary to run this test"),
    );

    let mut engine = Engine::spawn(&path)
        .await
        .expect("engine should spawn, handshake, and configure");

    let fen = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

    // The handler runs the engine under the lock, then hands the lines to
    // run_analysis; mirror that split here so the test drives the real wiring.
    let lines = engine
        .analyze(fen)
        .await
        .expect("engine should search the position");

    let response = run_analysis(lines, &MockProvider, fen)
        .await
        .expect("pipeline should produce an analysis");

    // MultiPV=3 → three lines; response arrays are parallel-indexed by line.
    assert_eq!(response.moves.len(), 3, "expected three lines of moves");
    assert_eq!(
        response.line_explanations.len(),
        response.moves.len(),
        "one explanation per line (the pipeline's length guard)",
    );
    assert!(!response.summary.is_empty(), "summary should be present");
    for line_moves in &response.moves {
        assert!(!line_moves.is_empty(), "each line should carry SAN moves");
    }

    engine
        .shutdown()
        .await
        .expect("engine should shut down cleanly");
}
