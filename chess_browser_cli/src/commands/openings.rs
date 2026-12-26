use chess_browser_core::openings::{self, Classification};
use chess_browser_core::{BoardState, ChessBrowserError, Color, Result};

const START_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

/// `opening`: names the opening of a FEN position, or of SAN moves played
/// from the starting position.
pub(crate) fn run_opening(input: &str) -> Result<()> {
    if input.contains('/') {
        let board = BoardState::new(Some(input))
            .map_err(|e| ChessBrowserError::Other(format!("Not a valid FEN: {e}")))?;
        println!("Position: {input}");
        match openings::lookup(&board) {
            Some(opening) => {
                println!("Opening:  {} {}", opening.eco, opening.name);
                println!("Line:     {}", opening.moves);
            }
            None => println!("No named opening for this position."),
        }
        return Ok(());
    }

    let ucis = parse_san_moves(input)?;
    match openings::classify_game(START_FEN, &ucis)? {
        Some(found) => {
            println!("Opening: {} {}", found.opening.eco, found.opening.name);
            if let Some(reached) = reached_by(START_FEN, &ucis, found.ply) {
                println!("Reached: after {reached}");
            }
            println!("Line:    {}", found.opening.moves);
        }
        None => println!("No named opening for these moves."),
    }
    Ok(())
}

/// The `Opening:` value of `show`: the classification and the move that
/// reached it, or `-`.
pub(crate) fn describe_game(initial_fen: &str, ucis: &[String]) -> String {
    match openings::classify_game(initial_fen, ucis) {
        Ok(Some(found)) => describe(&found, initial_fen, ucis),
        Ok(None) | Err(_) => "-".into(),
    }
}

fn describe(found: &Classification, initial_fen: &str, ucis: &[String]) -> String {
    let name = format!("{} {}", found.opening.eco, found.opening.name);
    match reached_by(initial_fen, ucis, found.ply) {
        Some(reached) => format!("{name} (after {reached})"),
        None => name,
    }
}

/// The numbered move that reached `ply` (`6. Be3`, `5... a6`), or `None` at
/// the initial position.
fn reached_by(initial_fen: &str, ucis: &[String], ply: usize) -> Option<String> {
    let last = ucis.get(ply.checked_sub(1)?)?;
    let mut board = BoardState::new(Some(initial_fen)).ok()?;
    for uci in &ucis[..ply - 1] {
        board.apply_uci(uci).ok()?;
    }
    let san = board.san_for_uci(last).ok()?;
    let number = board.fullmoves();
    Some(match board.turn_color() {
        Color::White => format!("{number}. {san}"),
        Color::Black => format!("{number}... {san}"),
    })
}

/// Parses SAN moves from the starting position into UCI. Move numbers
/// (`1.`, `1...`, also glued on as in `1.e4`) and a final result are
/// skipped.
fn parse_san_moves(text: &str) -> Result<Vec<String>> {
    let mut board = BoardState::new(None)?;
    let mut ucis = Vec::new();
    for token in text.split_ascii_whitespace() {
        if matches!(token, "*" | "1-0" | "0-1" | "1/2-1/2") {
            continue;
        }
        let san = strip_move_number(token);
        if san.is_empty() {
            continue;
        }
        let uci = board.apply_san_with_uci(san).map_err(|_| {
            ChessBrowserError::Other(format!(
                "'{san}' is not a legal move here (move {} for {})",
                board.fullmoves(),
                match board.turn_color() {
                    Color::White => "White",
                    Color::Black => "Black",
                }
            ))
        })?;
        ucis.push(uci);
    }
    Ok(ucis)
}

/// `12.e4` → `e4`, `12...` → ``; any other token is returned unchanged.
fn strip_move_number(token: &str) -> &str {
    let rest = token.trim_start_matches(|c: char| c.is_ascii_digit());
    if rest.len() < token.len() && rest.starts_with('.') {
        rest.trim_start_matches('.')
    } else {
        token
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_san_with_and_without_move_numbers() {
        let expected = ["e2e4", "c7c5", "g1f3"];
        assert_eq!(parse_san_moves("1. e4 c5 2. Nf3").unwrap(), expected);
        assert_eq!(parse_san_moves("1.e4 c5 2.Nf3 *").unwrap(), expected);
        assert_eq!(parse_san_moves("e4 c5 Nf3").unwrap(), expected);
        assert_eq!(
            parse_san_moves("1. e4 1... c5 2. Nf3 1-0").unwrap(),
            expected
        );
        assert!(parse_san_moves("").unwrap().is_empty());
    }

    #[test]
    fn reports_the_first_illegal_move() {
        let err = parse_san_moves("1. e4 e5 2. Ke3").unwrap_err().to_string();
        assert!(
            err.contains("'Ke3' is not a legal move here (move 2 for White)"),
            "{err}"
        );
        assert!(parse_san_moves("1. e4 Bb5").is_err());
    }

    #[test]
    fn strips_move_numbers_only() {
        assert_eq!(strip_move_number("12."), "");
        assert_eq!(strip_move_number("12..."), "");
        assert_eq!(strip_move_number("12.Nf3"), "Nf3");
        assert_eq!(strip_move_number("O-O"), "O-O");
        assert_eq!(strip_move_number("e4"), "e4");
    }

    #[test]
    fn describes_a_game_and_the_move_that_named_it() {
        let ucis = parse_san_moves("1. e4 c5 2. Nf3 d6 3. d4 cxd4 4. Nxd4 Nf6 5. Nc3 a6 6. Bg5 e6")
            .unwrap();
        assert_eq!(
            describe_game(START_FEN, &ucis),
            "B95 Sicilian Defense: Najdorf Variation (after 6... e6)"
        );
        let najdorf = &ucis[..10];
        assert_eq!(
            describe_game(START_FEN, najdorf),
            "B90 Sicilian Defense: Najdorf Variation (after 5... a6)"
        );
        assert_eq!(describe_game(START_FEN, &[]), "-");
    }

    #[test]
    fn numbers_moves_from_the_initial_position() {
        // Black to move at move 3 after 1. e4 e5 2. Nf3 Nc6 3. Bb5.
        let ruy_lopez = "r1bqkbnr/pppp1ppp/2n5/1B2p3/4P3/5N2/PPPP1PPP/RNBQK2R b KQkq - 3 3";
        let ucis = vec!["a7a6".to_string()];
        assert_eq!(reached_by(ruy_lopez, &ucis, 1).as_deref(), Some("3... a6"));
        assert_eq!(reached_by(ruy_lopez, &ucis, 0), None);
        assert_eq!(reached_by(ruy_lopez, &ucis, 2), None);
    }
}
