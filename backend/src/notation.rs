//! Chess notation helpers (FEN today; PGN later), built on shakmaty.
//!
//! Input arriving from the frontend is untrusted and validated here before it ever
//! reaches the engine — a malformed FEN could otherwise hang or crash the engine
//! process.

use anyhow::Context;
use shakmaty::fen::Fen;
use shakmaty::san::SanPlus;
use shakmaty::uci::UciMove;
use shakmaty::{CastlingMode, Chess, Color, Position};

/// Parses `fen` into a legal standard-chess position, or an error explaining
/// which step failed. The one place FEN text is turned into a position — the
/// string must both parse as FEN *and* yield a legal position, so illegal setups
/// (e.g. no king) are rejected, not just malformed text.
fn position_from_fen(fen: &str) -> anyhow::Result<Chess> {
    fen.parse::<Fen>()
        .context("invalid FEN")?
        .into_position(CastlingMode::Standard)
        .context("illegal position")
}

/// Returns `true` if `fen` parses into a legal standard chess position.
pub fn validate_fen(fen: &str) -> bool {
    position_from_fen(fen).is_ok()
}

/// Returns the side to move in `fen`. Errors if the FEN is invalid or illegal.
pub fn side_to_move(fen: &str) -> anyhow::Result<Color> {
    Ok(position_from_fen(fen)?.turn())
}

/// Converts a principal variation from UCI (`e2e4`) to SAN (`e4`), replaying the
/// moves from `fen` so each SAN reflects its true position — disambiguation and
/// check/mate suffixes (`+`/`#`) included.
///
/// Errors if the FEN is invalid or any move is illegal in sequence.
pub fn pv_to_san(fen: &str, pv: &[String]) -> anyhow::Result<Vec<String>> {
    let mut pos = position_from_fen(fen)?;

    let mut san = Vec::with_capacity(pv.len());
    for uci_str in pv {
        let uci: UciMove = uci_str
            .parse()
            .with_context(|| format!("invalid UCI move '{uci_str}'"))?;
        let mv = uci
            .to_move(&pos)
            .with_context(|| format!("illegal move '{uci_str}' in position"))?;
        san.push(SanPlus::from_move_and_play_unchecked(&mut pos, &mv).to_string());
    }
    Ok(san)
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

    #[test]
    fn converts_opening_pv() {
        let start = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
        let pv = vec!["e2e4".to_string(), "e7e5".to_string(), "g1f3".to_string()];
        assert_eq!(pv_to_san(start, &pv).unwrap(), vec!["e4", "e5", "Nf3"]);
    }

    #[test]
    fn renders_kingside_castle() {
        // White: Ke1, Ra1, Rh1; Black: Ke8, Ra8, Rh8 — both sides may castle.
        let pos = "r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1";
        let pv = vec!["e1g1".to_string()];
        assert_eq!(pv_to_san(pos, &pv).unwrap(), vec!["O-O"]);
    }

    #[test]
    fn renders_capture() {
        // After 1.e4 d5, White plays exd5.
        let pos = "rnbqkbnr/ppp1pppp/8/3p4/4P3/8/PPPP1PPP/RNBQKBNR w KQkq d6 0 2";
        let pv = vec!["e4d5".to_string()];
        assert_eq!(pv_to_san(pos, &pv).unwrap(), vec!["exd5"]);
    }

    #[test]
    fn adds_check_suffix() {
        // White: Ke1, Rf1; Black: Ke8. Rf8+ delivers check along the 8th rank.
        let pos = "4k3/8/8/8/8/8/8/4KR2 w - - 0 1";
        let pv = vec!["f1f8".to_string()];
        assert_eq!(pv_to_san(pos, &pv).unwrap(), vec!["Rf8+"]);
    }

    #[test]
    fn rejects_illegal_move() {
        let start = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
        // e2e5 is not a legal pawn move from the start.
        let pv = vec!["e2e5".to_string()];
        assert!(pv_to_san(start, &pv).is_err());
    }

    #[test]
    fn rejects_invalid_fen() {
        let pv = vec!["e2e4".to_string()];
        assert!(pv_to_san("not a fen", &pv).is_err());
    }

    #[test]
    fn reads_white_to_move() {
        let fen = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
        assert_eq!(side_to_move(fen).unwrap(), Color::White);
    }

    #[test]
    fn reads_black_to_move() {
        let fen = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR b KQkq - 0 1";
        assert_eq!(side_to_move(fen).unwrap(), Color::Black);
    }
}
