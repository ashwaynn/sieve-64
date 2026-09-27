//! Parser for the engine's UCI `info` output lines.
//!
//! Turns raw `info … multipv … score … pv …` text into typed [`EngineLine`]s.
//! Pure and synchronous — engine-free, so it is unit-tested on sample lines.

use std::collections::BTreeMap;

/// One principal variation reported by the engine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EngineLine {
    /// Rank among the reported lines: 1 = best.
    pub multipv: u32,
    /// Search depth (plies) this line was reported at.
    pub depth: u32,
    /// Evaluation, from the side-to-move's perspective.
    pub score: Score,
    /// Move sequence in UCI long algebraic notation, e.g. `["e2e4", "e7e5"]`.
    pub pv: Vec<String>,
}

/// Engine evaluation of a position, from the side-to-move's perspective.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Score {
    /// Centipawns (100 = one pawn).
    Centipawns(i32),
    /// Forced mate in this many moves (sign indicates which side).
    Mate(i32),
}

impl Score {
    /// Re-express this score from White's perspective.
    ///
    /// The engine reports scores relative to the side to move (positive = good for
    /// the mover). Flipping the sign when Black is to move makes `+` always mean
    /// "White is better" — the convention the prompt and the UI both display.
    pub fn white_pov(self, white_to_move: bool) -> Score {
        if white_to_move {
            self
        } else {
            match self {
                // saturating_neg guards the one overflow edge — negating i32::MIN,
                // which would panic (debug) or wrap (release). A real engine never
                // emits such a score, but the guard is free (branchless).
                Score::Centipawns(cp) => Score::Centipawns(cp.saturating_neg()),
                Score::Mate(n) => Score::Mate(n.saturating_neg()),
            }
        }
    }
}

/// Parse one UCI `info` line into an [`EngineLine`], or `None` if the line is not
/// a principal-variation line (e.g. `info string …`, `info … currmove …` with no
/// `pv`, or `bestmove …`).
///
/// Reads by scanning for the keywords `multipv`, `depth`, `score`, and `pv`; any
/// unrecognized tokens (`seldepth`, `nodes`, `lowerbound`, …) are ignored, so the
/// parser is robust to extra or reordered fields.
pub fn parse_info_line(line: &str) -> Option<EngineLine> {
    let tokens: Vec<&str> = line.split_whitespace().collect();

    // Principal-variation output always begins with `info`; skip anything else.
    if tokens.first().copied() != Some("info") {
        return None;
    }

    let mut multipv = None;
    let mut depth = None;
    let mut score = None;
    let mut pv = None;

    let mut i = 0;
    while i < tokens.len() {
        match tokens[i] {
            "multipv" => {
                multipv = tokens.get(i + 1).and_then(|t| t.parse().ok());
                i += 2;
            }
            "depth" => {
                depth = tokens.get(i + 1).and_then(|t| t.parse().ok());
                i += 2;
            }
            "score" => {
                score = match tokens.get(i + 1).copied() {
                    Some("cp") => tokens.get(i + 2).and_then(|t| t.parse().ok()).map(Score::Centipawns),
                    Some("mate") => tokens.get(i + 2).and_then(|t| t.parse().ok()).map(Score::Mate),
                    _ => None,
                };
                i += 3;
            }
            "pv" => {
                // `pv` runs to the end of the line.
                let moves: Vec<String> = tokens[i + 1..].iter().map(|s| s.to_string()).collect();
                if !moves.is_empty() {
                    pv = Some(moves);
                }
                break;
            }
            _ => i += 1,
        }
    }

    Some(EngineLine {
        multipv: multipv?,
        depth: depth?,
        score: score?,
        pv: pv?,
    })
}

/// Reduce the engine's raw `info` output to the final principal variations: the
/// deepest [`EngineLine`] for each `multipv` rank, sorted best-first.
///
/// The engine streams lines in increasing depth order, so for a given rank a later
/// line is deeper; keying a `BTreeMap` on `multipv` keeps the last (deepest) per
/// rank and yields them already sorted by rank. Non-PV lines parse to `None` and
/// are skipped.
pub fn top_lines(raw: &[String]) -> Vec<EngineLine> {
    let mut by_rank: BTreeMap<u32, EngineLine> = BTreeMap::new();
    for line in raw {
        if let Some(parsed) = parse_info_line(line) {
            by_rank.insert(parsed.multipv, parsed);
        }
    }
    by_rank.into_values().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_centipawn_line() {
        let line = "info depth 20 seldepth 28 multipv 1 score cp 34 nodes 1234 nps 900 time 500 pv e2e4 e7e5 g1f3";
        let parsed = parse_info_line(line).expect("should parse");
        assert_eq!(parsed.multipv, 1);
        assert_eq!(parsed.depth, 20);
        assert_eq!(parsed.score, Score::Centipawns(34));
        assert_eq!(parsed.pv, vec!["e2e4", "e7e5", "g1f3"]);
    }

    #[test]
    fn parses_mate_line() {
        let line = "info depth 15 multipv 2 score mate 5 pv f1c4 g8f6";
        let parsed = parse_info_line(line).expect("should parse");
        assert_eq!(parsed.multipv, 2);
        assert_eq!(parsed.score, Score::Mate(5));
        assert_eq!(parsed.pv, vec!["f1c4", "g8f6"]);
    }

    #[test]
    fn parses_negative_mate_score() {
        let line = "info depth 10 multipv 1 score mate -3 pv e1e2";
        let parsed = parse_info_line(line).expect("should parse");
        assert_eq!(parsed.score, Score::Mate(-3));
    }

    #[test]
    fn white_pov_flips_only_for_black_to_move() {
        // White to move: unchanged.
        assert_eq!(Score::Centipawns(30).white_pov(true), Score::Centipawns(30));
        assert_eq!(Score::Mate(5).white_pov(true), Score::Mate(5));
        // Black to move: sign flips, so `+` always means White is better.
        assert_eq!(Score::Centipawns(30).white_pov(false), Score::Centipawns(-30));
        assert_eq!(Score::Mate(5).white_pov(false), Score::Mate(-5));
    }

    #[test]
    fn white_pov_saturates_on_i32_min() {
        // The only negation-overflow edge: negating i32::MIN. saturating_neg clamps
        // to i32::MAX instead of panicking (debug) / wrapping (release). A real
        // engine never emits this; the test documents the deliberate guard.
        assert_eq!(
            Score::Centipawns(i32::MIN).white_pov(false),
            Score::Centipawns(i32::MAX)
        );
        assert_eq!(Score::Mate(i32::MIN).white_pov(false), Score::Mate(i32::MAX));
    }

    #[test]
    fn tolerates_unknown_and_bound_tokens() {
        // `lowerbound` can follow the score mid-search; unknown fields are ignored.
        let line = "info depth 18 multipv 1 score cp 50 lowerbound nodes 10 pv d2d4";
        let parsed = parse_info_line(line).expect("should parse");
        assert_eq!(parsed.score, Score::Centipawns(50));
        assert_eq!(parsed.pv, vec!["d2d4"]);
    }

    #[test]
    fn skips_info_string_line() {
        assert!(parse_info_line("info string NNUE evaluation using nn-abc.nnue").is_none());
    }

    #[test]
    fn skips_bestmove_line() {
        assert!(parse_info_line("bestmove e2e4 ponder e7e5").is_none());
    }

    #[test]
    fn skips_info_line_without_pv() {
        assert!(parse_info_line("info depth 1 currmove e2e4 currmovenumber 1").is_none());
    }

    fn sample(lines: &[&str]) -> Vec<String> {
        lines.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn top_lines_keeps_deepest_per_rank_sorted() {
        let raw = sample(&[
            "info depth 1 multipv 1 score cp 20 pv e2e4",
            "info depth 1 multipv 2 score cp 15 pv d2d4",
            "info string some noise",
            "info depth 2 multipv 1 score cp 25 pv e2e4 e7e5",
            "info depth 2 multipv 2 score cp 18 pv d2d4 d7d5",
            "info depth 2 multipv 3 score cp 12 pv g1f3",
        ]);

        let lines = top_lines(&raw);

        assert_eq!(lines.len(), 3);
        // sorted by rank
        assert_eq!(lines[0].multipv, 1);
        assert_eq!(lines[1].multipv, 2);
        assert_eq!(lines[2].multipv, 3);
        // deepest kept for ranks that appear at multiple depths
        assert_eq!(lines[0].depth, 2);
        assert_eq!(lines[0].score, Score::Centipawns(25));
        assert_eq!(lines[0].pv, vec!["e2e4", "e7e5"]);
    }

    #[test]
    fn top_lines_empty_input_is_empty() {
        assert!(top_lines(&[]).is_empty());
    }
}
