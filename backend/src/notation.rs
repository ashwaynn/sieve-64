//! Chess notation helpers (FEN today; PGN later), built on shakmaty.
//!
//! Input arriving from the frontend is untrusted and validated here before it ever
//! reaches the engine — a malformed FEN could otherwise hang or crash the engine
//! process.

use shakmaty::fen::Fen;
use shakmaty::{CastlingMode, Chess};

/// Returns `true` if `fen` parses into a legal standard chess position.
///
/// Delegates the work to shakmaty: the string must both parse as FEN *and* yield a
/// legal position (`into_position`), so illegal setups (e.g. no king) are rejected,
/// not just malformed text.
pub fn validate_fen(fen: &str) -> bool {
    match fen.parse::<Fen>() {
        Ok(parsed) => parsed
            .into_position::<Chess>(CastlingMode::Standard)
            .is_ok(),
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_start_position() {
        assert!(validate_fen(
            "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1"
        ));
    }

    #[test]
    fn accepts_legal_endgame() {
        // White: Ke1, Pe2. Black: Ke8. A legal, quiet position.
        assert!(validate_fen("4k3/8/8/8/8/8/4P3/4K3 w - - 0 1"));
    }

    #[test]
    fn rejects_empty_string() {
        assert!(!validate_fen(""));
    }

    #[test]
    fn rejects_gibberish() {
        assert!(!validate_fen("hello world"));
    }

    #[test]
    fn rejects_invalid_side_to_move() {
        assert!(!validate_fen(
            "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR x KQkq - 0 1"
        ));
    }

    #[test]
    fn rejects_illegal_position_empty_board() {
        // Parses as FEN, but has no kings — illegal, so `into_position` fails.
        assert!(!validate_fen("8/8/8/8/8/8/8/8 w - - 0 1"));
    }
}
