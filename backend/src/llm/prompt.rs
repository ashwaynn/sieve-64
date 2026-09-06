//! Prompt construction for the LLM analysis layer.
//!
//! Turns an [`AnalysisRequest`] into the two texts a provider sends: a static
//! [`SYSTEM_PROMPT`] (the coach role + rules) and a per-call user prompt built by
//! [`build_user_prompt`] (the position facts). Pure string building — no I/O — so
//! it is trivially unit-testable.

use shakmaty::Color;

use crate::chess_engine::parser::Score;

use super::AnalysisRequest;

/// The coach role and the rules the model must follow. Fully static — nothing is
/// interpolated, so it lives as a `const` and can later be prompt-cached as-is.
pub const SYSTEM_PROMPT: &str = "\
You are a chess coach explaining an engine's analysis to a human learner.
The engine's evaluations and moves are authoritative — explain them; never recompute, judge, or invent moves.
Evaluations are from White's perspective: positive means White is better, negative means Black is better.
Cite evaluations as the engine's numeric value (e.g. +0.33), never as verbal fractions of a pawn.
For each line, explain its strategic idea and why it's good or bad: pawn structure, key squares and files, piece activity, king safety, and the resulting plans for both sides. Then compare the lines against each other.
Write in a coach's voice using standard chess terms. Be concise and concrete — no filler, no restating the move list.
Respond with only this JSON: {\"summary\": string, \"line_explanations\": string[]}.
line_explanations has exactly one entry per line given, in the same order.
Do not include internal or system XML tags in your response.
Budget: each line explanation 3–5 sentences; summary 3–4 sentences.";

/// Build the per-call user prompt: the position, whose move it is, and the
/// engine's ranked lines (eval normalized to White's POV, moves in SAN).
pub fn build_user_prompt(req: &AnalysisRequest) -> String {
    let mut out = String::new();
    out.push_str(&format!("Position (FEN): {}\n", req.fen));
    out.push_str(&format!("Side to move: {}\n", color_name(req.to_move)));
    out.push_str("\nEngine lines (best first):\n");
    for line in &req.lines {
        let eval = format_score(line.score, req.to_move);
        let moves = line.moves.join(" ");
        out.push_str(&format!("{}. {} | {}\n", line.rank, eval, moves));
    }
    out
}

fn color_name(color: Color) -> &'static str {
    if color.is_white() { "White" } else { "Black" }
}

/// Format an engine score for the prompt, normalized to White's perspective.
///
/// The engine reports scores relative to the side to move (positive = good for
/// the mover), so we flip the sign when Black is to move. Then `+` always means
/// White is better. Centipawns become signed pawns (`+0.35`); a mate is stated
/// outright as who delivers it, so the model never misreads its direction.
fn format_score(score: Score, to_move: Color) -> String {
    let perspective = if to_move.is_white() { 1 } else { -1 };
    match score {
        Score::Centipawns(cp) => {
            let pawns = f64::from(cp * perspective) / 100.0;
            format!("{pawns:+.2}")
        }
        Score::Mate(n) => {
            let n = n * perspective;
            if n >= 0 {
                format!("White delivers checkmate in {n}")
            } else {
                format!("Black delivers checkmate in {}", -n)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{build_user_prompt, format_score};
    use crate::chess_engine::parser::Score;
    use crate::llm::{AnalysisRequest, RequestLine};
    use shakmaty::Color;

    #[test]
    fn centipawns_white_to_move_keeps_sign() {
        assert_eq!(format_score(Score::Centipawns(35), Color::White), "+0.35");
        assert_eq!(format_score(Score::Centipawns(-20), Color::White), "-0.20");
    }

    #[test]
    fn centipawns_black_to_move_flips_to_white_pov() {
        // +35 for the mover (Black) means Black stands better → White POV is -0.35.
        assert_eq!(format_score(Score::Centipawns(35), Color::Black), "-0.35");
    }

    #[test]
    fn mate_states_who_delivers_it() {
        // White to move and mating.
        assert_eq!(
            format_score(Score::Mate(5), Color::White),
            "White delivers checkmate in 5"
        );
        // Black to move and mating → from White's POV, Black mates.
        assert_eq!(
            format_score(Score::Mate(5), Color::Black),
            "Black delivers checkmate in 5"
        );
        // White to move but getting mated (negative) → Black mates.
        assert_eq!(
            format_score(Score::Mate(-3), Color::White),
            "Black delivers checkmate in 3"
        );
        // Black to move and getting mated → White mates.
        assert_eq!(
            format_score(Score::Mate(-3), Color::Black),
            "White delivers checkmate in 3"
        );
    }

    #[test]
    fn user_prompt_carries_facts_and_ranked_lines() {
        let req = AnalysisRequest {
            fen: "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1".to_string(),
            to_move: Color::White,
            lines: vec![RequestLine {
                rank: 1,
                score: Score::Centipawns(30),
                moves: vec!["e4".to_string(), "e5".to_string()],
            }],
        };
        let prompt = build_user_prompt(&req);
        assert!(prompt.contains("Side to move: White"));
        assert!(prompt.contains("1. +0.30 | e4 e5"));
    }
}
