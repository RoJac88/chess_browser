use std::collections::HashSet;

use crate::Result;
use crate::annotation::{AnnotatedMove, CommentTag};
use crate::board::BoardState;
use crate::types::{Color, GameResult, GameTags};

pub(crate) const STANDARD_TAGS: [&str; 9] = [
    "Event", "Site", "Date", "Round", "White", "Black", "Result", "WhiteElo", "BlackElo",
];

/// Serializes an edited game into canonical PGN text.
///
/// Standard tags are emitted from the edited [`GameTags`] in seven-tag-roster
/// order (plus WhiteElo/BlackElo and a FEN tag when the game starts from a
/// non-standard position). Custom tags that were present in the original file
/// (`raw_tags`) are preserved. The movetext is written with move numbers,
/// NAGs, comments, and variations (`( ... )` written right after the move they
/// branch from).
///
/// The result token comes from `tags.result`, falling back to the parsed
/// `outcome`; clearing the Result tag therefore re-writes the parsed result
/// unless the caller sends `Some(GameResult::Unknown)`.
pub fn serialize_game_with_initial_tags(
    raw_tags: &[(String, String)],
    tags: &GameTags,
    outcome: Option<GameResult>,
    initial_fen: &str,
    initial_comment: Option<&str>,
    initial_tags: &[CommentTag],
    moves: &[AnnotatedMove],
) -> Result<String> {
    let mut out = String::new();

    for (name, value) in build_tags(raw_tags, tags) {
        emit_tag(&mut out, &name, &value);
    }

    let standard_position = BoardState::new(None)?.fen() == initial_fen;
    if !standard_position {
        emit_tag(&mut out, "FEN", initial_fen);
        // PGN standard companion of a non-standard starting position.
        emit_tag(&mut out, "SetUp", "1");
    }

    out.push('\n');

    if initial_comment.is_some() || !initial_tags.is_empty() {
        emit_annotation_comment(&mut out, initial_comment.unwrap_or_default(), initial_tags);
        out.push('\n');
    }

    let mut board = if standard_position {
        BoardState::new(None)?
    } else {
        BoardState::new(Some(initial_fen))?
    };

    let mut movetext = String::new();
    let mut printed: Option<u32> = None;
    emit_movetext(&mut movetext, &mut board, moves, &mut printed)?;
    out.push_str(movetext.trim_start());

    let result = tags.result.or(outcome).unwrap_or(GameResult::Unknown);
    out.push(' ');
    out.push_str(result_str(result));
    out.push('\n');

    Ok(out)
}

fn build_tags(raw_tags: &[(String, String)], tags: &GameTags) -> Vec<(String, String)> {
    let date = tags.date.map(|d| {
        let y = d
            .year
            .map(|v| format!("{v:04}"))
            .unwrap_or_else(|| "????".into());
        let m = d
            .month
            .map(|v| format!("{v:02}"))
            .unwrap_or_else(|| "??".into());
        let day = d
            .day
            .map(|v| format!("{v:02}"))
            .unwrap_or_else(|| "??".into());
        format!("{y}.{m}.{day}")
    });

    let mut result: Vec<(String, String)> = Vec::with_capacity(STANDARD_TAGS.len() + 2);
    let standard: Vec<(&str, Option<String>)> = vec![
        ("Event", tags.event.clone()),
        ("Site", tags.site.clone()),
        ("Date", date),
        ("Round", tags.round.clone()),
        ("White", tags.white.clone()),
        ("Black", tags.black.clone()),
        ("Result", tags.result.map(result_str).map(str::to_string)),
        ("WhiteElo", tags.white_elo.map(|e| e.to_string())),
        ("BlackElo", tags.black_elo.map(|e| e.to_string())),
    ];
    for (name, value) in standard {
        if let Some(v) = value {
            result.push((name.to_string(), v));
        }
    }

    let standard_names: HashSet<&str> = STANDARD_TAGS.into_iter().collect();
    for (name, value) in raw_tags {
        // `FEN` and `SetUp` are emitted by the serializer itself, never
        // duplicated here.
        if name != "FEN"
            && name != "SetUp"
            && !standard_names.contains(name.as_str())
            && !result.iter().any(|(n, _)| n == name)
        {
            result.push((name.clone(), value.clone()));
        }
    }

    result
}

fn emit_tag(out: &mut String, name: &str, value: &str) {
    out.push('[');
    out.push_str(name);
    out.push_str(" \"");
    for c in value.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            _ => out.push(c),
        }
    }
    out.push_str("\"]\n");
}

pub(crate) fn result_str(result: GameResult) -> &'static str {
    match result {
        GameResult::WhiteWins => "1-0",
        GameResult::BlackWins => "0-1",
        GameResult::Draw => "1/2-1/2",
        GameResult::Unknown => "*",
    }
}

/// Only the ASCII glyphs that `pgn-reader` can parse back into NAGs are
/// written as symbols; any other single NAG (or a multi-NAG annotation) is
/// written numerically as `$n`.
fn single_nag_symbol(nag: u8) -> Option<&'static str> {
    match nag {
        1 => Some("!"),
        2 => Some("?"),
        3 => Some("!!"),
        4 => Some("??"),
        5 => Some("!?"),
        6 => Some("?!"),
        _ => None,
    }
}

fn emit_nags(out: &mut String, nags: &[u8]) {
    if nags.len() == 1
        && let Some(sym) = single_nag_symbol(nags[0])
    {
        out.push_str(sym);
        return;
    }
    for &n in nags {
        out.push_str(" $");
        out.push_str(&n.to_string());
    }
}

fn emit_move(
    out: &mut String,
    board: &mut BoardState,
    m: &AnnotatedMove,
    printed: &mut Option<u32>,
) -> Result<()> {
    let fullmove = board.fullmoves();
    out.push(' ');
    match board.turn_color() {
        Color::White => {
            out.push_str(&fullmove.to_string());
            out.push('.');
            out.push(' ');
            *printed = Some(fullmove);
        }
        Color::Black => {
            if *printed != Some(fullmove) {
                out.push_str(&fullmove.to_string());
                out.push_str("...");
                out.push(' ');
                *printed = Some(fullmove);
            }
        }
    }
    out.push_str(&m.san);
    emit_nags(out, &m.nags);
    if let Some(comment) = &m.comment {
        emit_annotation_comment(out, comment, &m.tags);
    } else if !m.tags.is_empty() {
        emit_annotation_comment(out, "", &m.tags);
    }
    if !m.uci.is_empty() {
        board.apply_uci(&m.uci)?;
    }
    Ok(())
}

fn emit_annotation_comment(out: &mut String, prose: &str, tags: &[crate::annotation::CommentTag]) {
    out.push('{');
    let mut sorted = tags.to_vec();
    sorted.sort_by(|a, b| a.key.cmp(&b.key));
    for tag in sorted {
        out.push('[');
        out.push_str(&tag.key);
        out.push(' ');
        out.push_str(&tag.value);
        out.push_str("] ");
    }
    for c in prose.chars() {
        if c != '{' && c != '}' {
            out.push(c);
        }
    }
    out.push('}');
}

fn emit_movetext(
    out: &mut String,
    board: &mut BoardState,
    moves: &[AnnotatedMove],
    printed: &mut Option<u32>,
) -> Result<()> {
    for m in moves {
        if m.uci.is_empty() {
            continue;
        }
        let pre = board.clone();
        emit_move(out, board, m, printed)?;
        for var in &m.variations {
            let mut var_text = String::new();
            let mut var_board = pre.clone();
            let mut var_printed: Option<u32> = None;
            emit_movetext(&mut var_text, &mut var_board, var, &mut var_printed)?;
            out.push_str(" (");
            out.push_str(var_text.trim_start());
            out.push(')');
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn standard() -> GameTags {
        GameTags {
            white: Some("Alice".into()),
            black: Some("Bob".into()),
            white_elo: None,
            black_elo: None,
            event: Some("Test".into()),
            site: Some("Home".into()),
            date: Some(crate::types::GameDate {
                year: Some(2026),
                month: Some(8),
                day: Some(10),
            }),
            round: Some("1".into()),
            result: Some(GameResult::WhiteWins),
        }
    }

    fn mv(san: &str, uci: &str) -> AnnotatedMove {
        AnnotatedMove {
            san: san.into(),
            uci: uci.into(),
            nags: vec![],
            comment: None,
            tags: vec![],
            variations: vec![],
        }
    }

    #[test]
    fn test_serialize_basic_game() {
        let tags = standard();
        let moves = vec![
            mv("e4", "e2e4"),
            mv("e5", "e7e5"),
            mv("Nf3", "g1f3"),
            mv("Nc6", "b8c6"),
        ];
        let out = serialize_game_with_initial_tags(
            &[],
            &tags,
            None,
            "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
            None,
            &[],
            &moves,
        )
        .unwrap();
        assert_eq!(
            out,
            "[Event \"Test\"]\n[Site \"Home\"]\n[Date \"2026.08.10\"]\n[Round \"1\"]\n[White \"Alice\"]\n[Black \"Bob\"]\n[Result \"1-0\"]\n\n1. e4 e5 2. Nf3 Nc6 1-0\n"
        );
    }

    #[test]
    fn test_serialize_custom_tags_preserved() {
        let raw_tags = vec![
            ("Event".to_string(), "Old".to_string()),
            ("White".to_string(), "Old White".to_string()),
            ("Black".to_string(), "Old Black".to_string()),
            ("Result".to_string(), "1-0".to_string()),
            ("Custom".to_string(), "keep me".to_string()),
        ];
        let tags = standard();
        let moves = vec![mv("e4", "e2e4"), mv("e5", "e7e5")];
        let out = serialize_game_with_initial_tags(
            &raw_tags,
            &tags,
            None,
            "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
            None,
            &[],
            &moves,
        )
        .unwrap();
        assert!(out.contains("[Custom \"keep me\"]\n"), "{out}");
        assert!(out.contains("[White \"Alice\"]\n"), "{out}");
    }

    #[test]
    fn test_serialize_escapes_tag_values() {
        let mut tags = standard();
        tags.white = Some("A\"\\B".into());
        let moves = vec![mv("e4", "e2e4"), mv("e5", "e7e5")];
        let out = serialize_game_with_initial_tags(
            &[],
            &tags,
            None,
            "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
            None,
            &[],
            &moves,
        )
        .unwrap();
        assert!(out.contains("[White \"A\\\"\\\\B\"]\n"), "{out}");
    }

    #[test]
    fn test_serialize_fen_tag() {
        let fen = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
        let tags = standard();
        let moves = vec![mv("e4", "e2e4"), mv("e5", "e7e5")];
        let out =
            serialize_game_with_initial_tags(&[], &tags, None, fen, None, &[], &moves).unwrap();
        assert!(!out.contains("[FEN"), "{out}");
        // A standard position carries no SetUp companion either.
        assert!(!out.contains("[SetUp"), "{out}");

        let fen960 = "rk1r3b/pppppppp/8/8/8/8/PPPPPPPP/RK1R3B w KQkq - 0 1";
        let moves2 = vec![mv("O-O", "b1d1")];
        let out2 = serialize_game_with_initial_tags(&[], &tags, None, fen960, None, &[], &moves2)
            .unwrap();
        assert!(
            out2.contains("[FEN \"rk1r3b/pppppppp/8/8/8/8/PPPPPPPP/RK1R3B w KQkq - 0 1\"]\n"),
            "{out2}"
        );
        assert!(out2.contains("[SetUp \"1\"]\n"), "{out2}");
    }

    #[test]
    fn test_serialize_fen_tag_never_duplicated() {
        // A game opened from a file with a FEN tag carries it in `raw_tags`;
        // the serializer must not write it (or the SetUp companion) a second
        // time.
        let fen960 = "rk1r3b/pppppppp/8/8/8/8/PPPPPPPP/RK1R3B w KQkq - 0 1";
        let raw_tags = vec![
            ("FEN".to_string(), fen960.to_string()),
            ("SetUp".to_string(), "1".to_string()),
            ("Custom".to_string(), "keep me".to_string()),
        ];
        let tags = standard();
        let moves = vec![mv("O-O", "b1d1")];
        let out = serialize_game_with_initial_tags(&raw_tags, &tags, None, fen960, None, &[], &moves)
            .unwrap();
        let fen_lines = out.matches("[FEN").count();
        assert_eq!(fen_lines, 1, "{out}");
        let setup_lines = out.matches("[SetUp").count();
        assert_eq!(setup_lines, 1, "{out}");
        assert!(out.contains("[Custom \"keep me\"]\n"), "{out}");
    }

    #[test]
    fn test_serialize_nags() {
        let tags = standard();
        let mut e4 = mv("e4", "e2e4");
        e4.nags = vec![1];
        let mut e5 = mv("e5", "e7e5");
        e5.nags = vec![7];
        let mut d4 = mv("d4", "d2d4");
        d4.nags = vec![2, 42];
        let moves = vec![e4, e5, d4];
        let out = serialize_game_with_initial_tags(
            &[],
            &tags,
            None,
            "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
            None,
            &[],
            &moves,
        )
        .unwrap();
        assert!(out.contains("1. e4! e5 $7 2. d4 $2 $42"), "{out}");
    }

    #[test]
    fn test_serialize_comments_and_variations() {
        let tags = standard();
        let mut e4 = mv("e4", "e2e4");
        e4.comment = Some("good {brace} }".into());
        let mut d4 = mv("d4", "d2d4");
        d4.comment = Some("alt".into());
        let mut d5 = mv("d5", "d7d5");
        d5.comment = Some("reply".into());
        e4.variations.push(vec![d4, d5]);
        let moves = vec![e4, mv("e5", "e7e5")];
        let out = serialize_game_with_initial_tags(
            &[],
            &tags,
            None,
            "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
            None,
            &[],
            &moves,
        )
        .unwrap();
        assert_eq!(
            out,
            "[Event \"Test\"]\n[Site \"Home\"]\n[Date \"2026.08.10\"]\n[Round \"1\"]\n[White \"Alice\"]\n[Black \"Bob\"]\n[Result \"1-0\"]\n\n1. e4{good brace } (1. d4{alt} d5{reply}) e5 1-0\n"
        );
    }

    #[test]
    fn test_serialize_comment_tags_before_prose_in_key_order() {
        let tags = standard();
        let mut e4 = mv("e4", "e2e4");
        e4.comment = Some("human note".into());
        e4.tags = vec![
            crate::CommentTag::new("%eval", "0.42"),
            crate::CommentTag::new("%clk", "0:05:03.3"),
        ];
        let out = serialize_game_with_initial_tags(
            &[],
            &tags,
            None,
            "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
            None,
            &[],
            &[e4, mv("e5", "e7e5")],
        )
        .unwrap();
        assert!(
            out.contains("e4{[%clk 0:05:03.3] [%eval 0.42] human note}"),
            "{out}"
        );
    }

    #[test]
    fn test_serialize_initial_comment_tags_before_prose() {
        let tags = standard();
        let out = serialize_game_with_initial_tags(
            &[],
            &tags,
            None,
            "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
            Some("opening"),
            &[crate::CommentTag::new("%eval", "0.32,18")],
            &[mv("e4", "e2e4")],
        )
        .unwrap();
        assert!(out.contains("{[%eval 0.32,18] opening}"), "{out}");
    }

    #[test]
    fn test_serialize_variation_with_black_first_move() {
        let tags = standard();
        let e4 = mv("e4", "e2e4");
        // A variation on the black reply e5 is an alternative to it, played
        // from the position before it (black to move), so it is numbered "1...".
        let mut e5 = mv("e5", "e7e5");
        e5.variations
            .push(vec![mv("c5", "c7c5"), mv("Nc3", "b1c3")]);
        let moves = vec![e4, e5, mv("Nf3", "g1f3")];
        let out = serialize_game_with_initial_tags(
            &[],
            &tags,
            None,
            "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
            None,
            &[],
            &moves,
        )
        .unwrap();
        assert_eq!(
            out,
            "[Event \"Test\"]\n[Site \"Home\"]\n[Date \"2026.08.10\"]\n[Round \"1\"]\n[White \"Alice\"]\n[Black \"Bob\"]\n[Result \"1-0\"]\n\n1. e4 e5 (1... c5 2. Nc3) 2. Nf3 1-0\n"
        );
    }

    #[test]
    fn test_serialize_roundtrip_via_reader() {
        let tags = standard();
        let mut e4 = mv("e4", "e2e4");
        e4.nags = vec![1];
        e4.comment = Some("nice".into());
        let mut d4 = mv("d4", "d2d4");
        d4.nags = vec![5];
        d4.comment = Some("alt".into());
        let d5 = mv("d5", "d7d5");
        e4.variations.push(vec![d4, d5]);
        let moves = vec![e4, mv("e5", "e7e5")];
        let out = serialize_game_with_initial_tags(
            &[],
            &tags,
            None,
            "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
            None,
            &[],
            &moves,
        )
        .unwrap();

        let path = std::env::temp_dir()
            .join("chess_browser_test")
            .join(format!("writer_{}.pgn", std::process::id()));
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &out).unwrap();
        let (games, errors) =
            crate::pgn::collect_games_bytes(&std::fs::read(&path).unwrap()).unwrap();
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(games.len(), 1);
        let ann = games[0].annotations.as_ref().unwrap();
        assert_eq!(ann.moves.len(), 2);
        assert_eq!(ann.moves[0].nags, vec![1]);
        assert_eq!(ann.moves[0].comment.as_deref(), Some("nice"));
        assert_eq!(ann.moves[0].variations.len(), 1);
        assert_eq!(ann.moves[0].variations[0].len(), 2);
        assert_eq!(games[0].outcome, Some(GameResult::WhiteWins));
    }
}
