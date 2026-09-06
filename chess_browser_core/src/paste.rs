use crate::annotation::{AnnotatedGame, AnnotatedMove};
use crate::board::BoardState;
use crate::game_view;
use crate::pgn_writer::result_str;
use crate::types::{GameDate, GameResult, GameTags};
use crate::{ChessBrowserError, GameViewData, Result};

/// A game parsed from PGN text, ready to be merged into a viewer buffer.
pub struct ParsedPgnGame {
    pub initial_fen: String,
    pub initial_comment: Option<String>,
    pub tags: GameTags,
    /// All tags in file order, including custom (non-standard) ones. The copy
    /// path serializes them directly; the paste path merges the custom ones
    /// (see [`crate::types::split_custom_tags`]) into the merged view.
    pub raw_tags: Vec<(String, String)>,
    pub annotations: AnnotatedGame,
}

/// Parses PGN text into the first complete game it contains.
///
/// Moves are replayed from the game's own starting position, so an illegal
/// move in the pasted PGN is reported as an error rather than producing a
/// broken merge. Fails when no game can be parsed.
pub fn parse_pgn_text(text: &str) -> Result<ParsedPgnGame> {
    let (games, errors) = crate::pgn::collect_games_bytes(text.as_bytes())?;
    let g = match games
        .into_iter()
        .find(|g| g.moves.iter().any(|m| !m.uci.is_empty()))
    {
        Some(g) => g,
        None => {
            let msg = errors
                .first()
                .map(|(_, e)| e.clone())
                .unwrap_or_else(|| "No game found in pasted text".into());
            return Err(ChessBrowserError::PasteParse(format!(
                "Could not parse pasted PGN: {msg}"
            )));
        }
    };

    let initial_fen = g.initial_fen;
    let initial_comment = g
        .annotations
        .as_ref()
        .and_then(|a| a.initial_comment.clone());
    let mut tags = g.tags;
    if tags.result.is_none() {
        tags.result = g.outcome;
    }
    let annotations = match g.annotations {
        Some(a) => a,
        None => {
            let ucis: Vec<String> = g.moves.iter().map(|m| m.uci.clone()).collect();
            crate::annotation::annotated_from_ucis(&initial_fen, &ucis)?
        }
    };

    if annotations.moves.is_empty() {
        return Err(ChessBrowserError::PasteParse(
            "No moves found in pasted PGN".into(),
        ));
    }

    Ok(ParsedPgnGame {
        initial_fen,
        initial_comment,
        tags,
        raw_tags: g.raw_tags,
        annotations,
    })
}

/// Parses PGN text and returns the game-identity hash of every game it
/// contains that has at least one move, in file order.
///
/// The hashes follow the same dedup convention as database imports, so two
/// PGN sources can be compared for "same games" regardless of formatting or
/// ordering. Games without moves (e.g. stray text or header-only games) are
/// skipped, matching the app's notion of a pasteable game.
pub fn pgn_identity_hashes(text: &str) -> Result<Vec<u64>> {
    let (games, _errors) = crate::pgn::collect_games_bytes(text.as_bytes())?;
    Ok(games
        .iter()
        .filter(|g| g.moves.iter().any(|m| !m.uci.is_empty()))
        .map(|g| g.identity_hash)
        .collect())
}

/// Serializes a viewer buffer to canonical PGN text with all header tags.
///
/// `raw_tags` supplies custom (non-standard) tags — the viewer's current
/// headers (loaded from the database or entered for a new game) for
/// cbdb-backed games, and the stored file tags for a PGN-backed game. The
/// buffer's standard tags, initial comment, position and move tree
/// (including unsaved edits) are taken from `tags`/`annotations`.
pub fn serialize_buffer_to_pgn(
    raw_tags: &[(String, String)],
    tags: &GameTags,
    initial_fen: &str,
    initial_comment: Option<&str>,
    annotations: &AnnotatedGame,
) -> Result<String> {
    crate::pgn_writer::serialize_game_with_initial_tags(
        raw_tags,
        tags,
        None,
        initial_fen,
        initial_comment,
        &annotations.initial_tags,
        &annotations.moves,
    )
}

/// How a pasted game that conflicts with the current buffer should be merged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasteMode {
    /// Apply directly when there is no conflict; otherwise ask the caller to
    /// pick [`PasteMode::Mainline`] or [`PasteMode::Variation`].
    Auto,
    /// The pasted PGN becomes the mainline from the divergence point.
    Mainline,
    /// The pasted PGN is inserted as a variation at the divergence point.
    Variation,
}

impl PasteMode {
    pub fn from_opt(s: Option<&str>) -> Self {
        match s {
            Some("mainline") => PasteMode::Mainline,
            Some("variation") => PasteMode::Variation,
            _ => PasteMode::Auto,
        }
    }
}

/// Everything the paste engine needs: the current viewer buffer plus the
/// parsed pasted game.
pub struct PasteRequest<'a> {
    pub game_id: u32,
    pub buffer_annotations: &'a AnnotatedGame,
    pub buffer_tags: &'a GameTags,
    /// Custom (non-standard) headers of the viewer buffer. Merged with the
    /// pasted game's headers using the same precedence as `buffer_tags`.
    pub buffer_custom_tags: &'a [(String, String)],
    pub buffer_initial_fen: &'a str,
    pub pasted: ParsedPgnGame,
    pub mode: PasteMode,
}

/// Result of a paste operation.
#[derive(Debug)]
pub enum PasteOutcome {
    /// The buffer was updated; the frontend should swap in the new view.
    Applied { data: Box<GameViewData> },
    /// The pasted game diverges from the buffer and the caller must choose how
    /// to proceed. No mutation happened.
    Conflict {
        /// 0-based ply at which the mainlines diverge.
        ply: usize,
        buffer_san: String,
        pasted_san: String,
        can_insert_variation: bool,
    },
}

/// Merges a pasted game into the current buffer.
///
/// Conflict detection walks the two mainlines (UCI-wise) from the root. When
/// the buffer is a prefix of the pasted game (or they are identical) the
/// mainline is extended and headers merged with the buffer taking precedence.
/// Otherwise the result depends on [`PasteMode`]. The merged tree is replayed
/// from its starting position to validate legality and variation depth before
/// a [`GameViewData`] is rendered.
pub fn apply_paste(req: PasteRequest<'_>) -> Result<PasteOutcome> {
    let pasted = req.pasted;
    let buffer = req.buffer_annotations;
    let buffer_tags = req.buffer_tags;
    let pasted_customs = crate::types::split_custom_tags(&pasted.raw_tags);
    let same_fen = pasted.initial_fen == req.buffer_initial_fen;

    if !same_fen {
        return apply_different_position(
            req.game_id,
            buffer,
            buffer_tags,
            req.buffer_custom_tags,
            pasted_customs,
            pasted,
            req.mode,
        );
    }

    let pasted_moves = &pasted.annotations.moves;
    let buffer_moves = &buffer.moves;
    let i = divergence_index(buffer_moves, pasted_moves);

    let conflict = i < buffer_moves.len() && i < pasted_moves.len();

    if !conflict {
        let mut moves = buffer_moves.clone();
        if i < pasted_moves.len() {
            moves.extend(pasted_moves[i..].iter().cloned());
        }
        let tags = fill_empty_tags(buffer_tags, &pasted.tags);
        let custom_tags = merge_custom_tags(req.buffer_custom_tags, &pasted_customs);
        return build_view(
            req.game_id,
            req.buffer_initial_fen.to_string(),
            tags,
            AnnotatedGame {
                initial_comment: buffer.initial_comment.clone(),
                initial_tags: buffer.initial_tags.clone(),
                moves,
            },
        )
        .map(|mut data| {
            data.tags.custom_tags = custom_tags;
            PasteOutcome::Applied {
                data: Box::new(data),
            }
        });
    }

    match req.mode {
        PasteMode::Auto => {
            let branch_depth = max_variation_depth(&pasted_moves[i..]);
            Ok(PasteOutcome::Conflict {
                ply: i,
                buffer_san: buffer_moves[i].san.clone(),
                pasted_san: pasted_moves[i].san.clone(),
                can_insert_variation: branch_depth <= crate::MAX_VARIATION_DEPTH,
            })
        }
        PasteMode::Mainline => {
            let mut moves: Vec<AnnotatedMove> = buffer_moves[..i].to_vec();
            let mut pasted_tail: Vec<AnnotatedMove> = pasted_moves[i..].to_vec();
            let mut buffer_suffix: Vec<AnnotatedMove> = buffer_moves[i..].to_vec();
            if !buffer_suffix.is_empty() && !pasted_tail.is_empty() {
                if let Some(last) = buffer_suffix.last_mut()
                    && let Some(source) = source_comment(buffer_tags)
                {
                    last.comment = match last.comment.take() {
                        Some(existing) if !existing.trim().is_empty() => {
                            Some(format!("{existing}\n{source}"))
                        }
                        _ => Some(source),
                    };
                }
                pasted_tail[0].variations.push(buffer_suffix);
            }
            moves.extend(pasted_tail);
            let pasted_has_initial_comment =
                pasted.initial_comment.is_some() || !pasted.annotations.initial_tags.is_empty();
            let initial_comment = if pasted_has_initial_comment {
                pasted.initial_comment.clone()
            } else {
                buffer.initial_comment.clone()
            };
            let initial_tags = if pasted_has_initial_comment {
                pasted.annotations.initial_tags.clone()
            } else {
                buffer.initial_tags.clone()
            };
            let tags = overwrite_tags(buffer_tags, &pasted.tags);
            let custom_tags = merge_custom_tags(&pasted_customs, req.buffer_custom_tags);
            build_view(
                req.game_id,
                req.buffer_initial_fen.to_string(),
                tags,
                AnnotatedGame {
                    initial_comment,
                    initial_tags,
                    moves,
                },
            )
            .map(|mut data| {
                data.tags.custom_tags = custom_tags;
                PasteOutcome::Applied {
                    data: Box::new(data),
                }
            })
        }
        PasteMode::Variation => {
            let mut pasted_branch: Vec<AnnotatedMove> = pasted_moves[i..].to_vec();
            if let Some(last) = pasted_branch.last_mut()
                && let Some(source) = source_comment(&pasted.tags)
            {
                last.comment = match last.comment.take() {
                    Some(existing) if !existing.trim().is_empty() => {
                        Some(format!("{existing}\n{source}"))
                    }
                    _ => Some(source),
                };
            }
            let mut moves = buffer_moves.clone();
            if !pasted_branch.is_empty() {
                moves[i].variations.push(pasted_branch);
            }
            build_view(
                req.game_id,
                req.buffer_initial_fen.to_string(),
                buffer_tags.clone(),
                AnnotatedGame {
                    initial_comment: buffer.initial_comment.clone(),
                    initial_tags: buffer.initial_tags.clone(),
                    moves,
                },
            )
            .map(|mut data| {
                data.tags.custom_tags = req.buffer_custom_tags.to_vec();
                PasteOutcome::Applied {
                    data: Box::new(data),
                }
            })
        }
    }
}

/// The pasted game starts from a different position than the buffer. Its moves
/// cannot extend the buffer or be inserted as a variation (they would not be
/// legal from the buffer's position), so the only option is a full replace —
/// pasted FEN, moves, and pasted non-empty tags.
fn apply_different_position(
    game_id: u32,
    buffer: &AnnotatedGame,
    buffer_tags: &GameTags,
    buffer_custom_tags: &[(String, String)],
    pasted_customs: Vec<(String, String)>,
    pasted: ParsedPgnGame,
    mode: PasteMode,
) -> Result<PasteOutcome> {
    if mode == PasteMode::Variation {
        return Err(ChessBrowserError::Other(
            "The pasted game starts from a different position and cannot be inserted as a variation"
                .into(),
        ));
    }
    if mode == PasteMode::Auto {
        return Ok(PasteOutcome::Conflict {
            ply: 0,
            buffer_san: buffer
                .moves
                .first()
                .map(|m| m.san.clone())
                .unwrap_or_default(),
            pasted_san: pasted
                .annotations
                .moves
                .first()
                .map(|m| m.san.clone())
                .unwrap_or_default(),
            can_insert_variation: false,
        });
    }
    let pasted_has_initial_comment =
        pasted.initial_comment.is_some() || !pasted.annotations.initial_tags.is_empty();
    let initial_comment = if pasted_has_initial_comment {
        pasted.initial_comment.clone()
    } else {
        buffer.initial_comment.clone()
    };
    let mut annotations = pasted.annotations;
    annotations.initial_comment = initial_comment;
    if !pasted_has_initial_comment {
        annotations.initial_tags = buffer.initial_tags.clone();
    }
    let tags = overwrite_tags(buffer_tags, &pasted.tags);
    let custom_tags = merge_custom_tags(&pasted_customs, buffer_custom_tags);
    build_view(game_id, pasted.initial_fen, tags, annotations).map(|mut data| {
        data.tags.custom_tags = custom_tags;
        PasteOutcome::Applied {
            data: Box::new(data),
        }
    })
}

fn divergence_index(buffer_moves: &[AnnotatedMove], pasted_moves: &[AnnotatedMove]) -> usize {
    let n = buffer_moves.len().min(pasted_moves.len());
    let mut i = 0;
    while i < n && buffer_moves[i].uci == pasted_moves[i].uci {
        i += 1;
    }
    i
}

/// Deepest variation nesting of `moves`, counting the moves themselves as
/// depth 1. Used to decide whether a pasted branch fits within
/// [`crate::MAX_VARIATION_DEPTH`] when inserted as a variation.
fn max_variation_depth(moves: &[AnnotatedMove]) -> usize {
    fn rec(mv: &AnnotatedMove, depth: usize) -> usize {
        let mut d = depth;
        for seq in &mv.variations {
            for m in seq {
                d = d.max(rec(m, depth + 1));
            }
        }
        d
    }
    moves.iter().map(|m| rec(m, 1)).max().unwrap_or(0)
}

/// Replays and renders the merged game: validates legality and variation
/// depth, then builds a [`GameViewData`] from the annotation tree.
fn build_view(
    game_id: u32,
    initial_fen: String,
    tags: GameTags,
    annotations: AnnotatedGame,
) -> Result<GameViewData> {
    let mut board = BoardState::new(Some(&initial_fen))?;
    for mv in &annotations.moves {
        game_view::validate_annotated_move(&mut board, mv, 0)?;
    }
    let mainline: Vec<String> = annotations
        .moves
        .iter()
        .filter(|m| !m.uci.is_empty())
        .map(|m| m.uci.clone())
        .collect();
    crate::build_game_view(
        game_id,
        initial_fen,
        &mainline,
        Some(&annotations),
        &tags,
        None,
    )
}

fn is_blank(s: Option<&str>) -> bool {
    s.map(|v| v.trim().is_empty()).unwrap_or(true)
}

/// Merges custom header lists by tag name: `preferred` entries win on
/// duplicate names and keep their order, unique `other` entries are appended
/// in their original order. Mirrors the per-name precedence of
/// [`fill_empty_tags`]/[`overwrite_tags`] for the standard roster.
fn merge_custom_tags(
    preferred: &[(String, String)],
    other: &[(String, String)],
) -> Vec<(String, String)> {
    let mut result = preferred.to_vec();
    for (name, value) in other {
        if !result.iter().any(|(existing, _)| existing == name) {
            result.push((name.clone(), value.clone()));
        }
    }
    result
}

/// Buffer takes precedence: a non-empty buffer tag wins, otherwise the pasted
/// value fills the gap. Unknown results (`*`), all-unknown dates, empty Elo and
/// blank text tags are treated as empty.
fn fill_empty_tags(base: &GameTags, other: &GameTags) -> GameTags {
    GameTags {
        white: pick_str(base.white.as_deref(), other.white.as_deref()),
        black: pick_str(base.black.as_deref(), other.black.as_deref()),
        white_elo: base.white_elo.or(other.white_elo),
        black_elo: base.black_elo.or(other.black_elo),
        event: pick_str(base.event.as_deref(), other.event.as_deref()),
        site: pick_str(base.site.as_deref(), other.site.as_deref()),
        date: pick_date(base.date, other.date),
        round: pick_str(base.round.as_deref(), other.round.as_deref()),
        result: pick_result(base.result, other.result),
    }
}

/// Pasted takes precedence: a non-empty pasted tag overwrites the buffer, and
/// a blank pasted tag leaves the buffer untouched.
fn overwrite_tags(base: &GameTags, other: &GameTags) -> GameTags {
    GameTags {
        white: pick_str(other.white.as_deref(), base.white.as_deref()),
        black: pick_str(other.black.as_deref(), base.black.as_deref()),
        white_elo: other.white_elo.or(base.white_elo),
        black_elo: other.black_elo.or(base.black_elo),
        event: pick_str(other.event.as_deref(), base.event.as_deref()),
        site: pick_str(other.site.as_deref(), base.site.as_deref()),
        date: pick_date(other.date, base.date),
        round: pick_str(other.round.as_deref(), base.round.as_deref()),
        result: pick_result(other.result, base.result),
    }
}

fn pick_str(preferred: Option<&str>, fallback: Option<&str>) -> Option<String> {
    if !is_blank(preferred) {
        preferred.map(|v| v.trim().to_string())
    } else if !is_blank(fallback) {
        fallback.map(|v| v.trim().to_string())
    } else {
        None
    }
}

fn pick_date(preferred: Option<GameDate>, fallback: Option<GameDate>) -> Option<GameDate> {
    if known_date(preferred) {
        preferred
    } else if known_date(fallback) {
        fallback
    } else {
        None
    }
}

fn known_date(d: Option<GameDate>) -> bool {
    matches!(d, Some(d) if d.year.is_some() || d.month.is_some() || d.day.is_some())
}

fn pick_result(preferred: Option<GameResult>, fallback: Option<GameResult>) -> Option<GameResult> {
    if matches!(preferred, Some(r) if r != GameResult::Unknown) {
        preferred
    } else if matches!(fallback, Some(r) if r != GameResult::Unknown) {
        fallback
    } else {
        None
    }
}

/// Builds the source line appended to the end of a pasted game inserted as a
/// variation: `White - Black, Event, Location, Year, Result`. Empty parts are
/// omitted; the Year is the year component of the Date tag and the Location is
/// the Site tag. A `*` result is treated as absent.
fn source_comment(tags: &GameTags) -> Option<String> {
    let mut parts: Vec<String> = Vec::new();
    let white = tags
        .white
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let black = tags
        .black
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    match (white, black) {
        (Some(w), Some(b)) => parts.push(format!("{w} - {b}")),
        (Some(w), None) => parts.push(w.to_string()),
        (None, Some(b)) => parts.push(b.to_string()),
        (None, None) => {}
    }
    if let Some(e) = tags
        .event
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        parts.push(e.to_string());
    }
    if let Some(s) = tags
        .site
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        parts.push(s.to_string());
    }
    if let Some(y) = tags.date.and_then(|d| d.year) {
        parts.push(format!("{y:04}"));
    }
    if let Some(r) = tags.result
        && r != GameResult::Unknown
    {
        parts.push(result_str(r).to_string());
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join(", "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::AnnotatedGame;
    use crate::annotation::normalize_nags;
    use crate::types::GameDate;

    const STD_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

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

    fn ann(moves: Vec<AnnotatedMove>) -> AnnotatedGame {
        AnnotatedGame {
            initial_comment: None,
            initial_tags: Vec::new(),
            moves,
        }
    }

    fn buf_tags() -> GameTags {
        GameTags {
            white: Some("Alice".into()),
            black: Some("Bob".into()),
            white_elo: None,
            black_elo: None,
            event: Some("Buffer Event".into()),
            site: None,
            date: None,
            round: None,
            result: Some(GameResult::WhiteWins),
        }
    }

    fn request<'a>(
        buffer: &'a AnnotatedGame,
        buf_tags: &'a GameTags,
        pgn: &str,
        mode: PasteMode,
    ) -> PasteRequest<'a> {
        let pasted = parse_pgn_text(pgn).unwrap();
        PasteRequest {
            game_id: 7,
            buffer_annotations: buffer,
            buffer_tags: buf_tags,
            buffer_custom_tags: &[],
            buffer_initial_fen: STD_FEN,
            pasted,
            mode,
        }
    }

    fn applied(data: GameViewData) -> AnnotatedGame {
        crate::annotated_game_from_tree_with_initial_tags(
            data.initial_comment.clone(),
            data.initial_tags.clone(),
            &data.tree,
        )
    }

    #[test]
    fn parse_basic() {
        let pgn = "[Event \"E\"]\n[White \"W\"]\n[Black \"B\"]\n[Result \"1-0\"]\n[Custom \"x\"]\n\n{pre} 1. e4! e5 1-0\n";
        let g = parse_pgn_text(pgn).unwrap();
        assert_eq!(g.initial_fen, STD_FEN);
        assert_eq!(g.initial_comment.as_deref(), Some("pre"));
        assert_eq!(g.tags.event.as_deref(), Some("E"));
        assert_eq!(g.tags.result, Some(GameResult::WhiteWins));
        assert!(g.raw_tags.iter().any(|(k, v)| k == "Custom" && v == "x"));
        assert_eq!(g.annotations.moves.len(), 2);
        assert_eq!(g.annotations.moves[0].nags, vec![1]);
    }

    #[test]
    fn parse_invalid_errors() {
        assert!(parse_pgn_text("not a pgn at all").is_err());
        assert!(parse_pgn_text("").is_err());
    }

    #[test]
    fn parse_illegal_move_errors() {
        assert!(parse_pgn_text("[White \"A\"]\n[Black \"B\"]\n\n1. e4 Qh3 *\n").is_err());
    }

    #[test]
    fn extend_mainline_and_merge_tags() {
        let buffer = ann(vec![mv("e4", "e2e4"), mv("e5", "e7e5")]);
        let pasted = "[Event \"Pasted Event\"]\n[White \"Pasted White\"]\n[Black \"Pasted Black\"]\n[Site \"Home\"]\n[Result \"1-0\"]\n\n1. e4 e5 2. Nf3 Nc6 1-0\n";
        let out = apply_paste(request(&buffer, &buf_tags(), pasted, PasteMode::Auto)).unwrap();
        let PasteOutcome::Applied { data } = out else {
            panic!("expected applied");
        };
        let merged = applied(*data.clone());
        assert_eq!(merged.moves.len(), 4);
        assert_eq!(merged.moves[2].uci, "g1f3");
        assert_eq!(merged.moves[3].uci, "b8c6");
        // Buffer tags take precedence; pasted fills the empty Site.
        assert_eq!(data.tags.event, "Buffer Event");
        assert_eq!(data.tags.white, "Alice");
        assert_eq!(data.tags.site, "Home");
        assert_eq!(data.tags.result, "1-0");
    }

    #[test]
    fn paste_extend_merges_custom_tags_with_buffer_precedence() {
        let buffer = ann(vec![mv("e4", "e2e4")]);
        let pasted = concat!(
            "[White \"P\"][Black \"Q\"][Event \"E\"]\n",
            "[Annotator \"Kasparov\"][TimeControl \"60+0\"][SetUp \"1\"]\n\n",
            "1. e4 e5 1-0\n"
        );
        let tags = buf_tags();
        let buffer_customs = vec![("TimeControl".to_string(), "300+2".to_string())];
        let mut req = request(&buffer, &tags, pasted, PasteMode::Auto);
        req.buffer_custom_tags = &buffer_customs;
        let out = apply_paste(req).unwrap();
        let PasteOutcome::Applied { data } = out else {
            panic!("expected applied");
        };
        // Buffer wins the shared name; pasted fills the gap; SetUp is
        // filtered out of the customs.
        assert_eq!(
            data.tags.custom_tags,
            vec![
                ("TimeControl".to_string(), "300+2".to_string()),
                ("Annotator".to_string(), "Kasparov".to_string()),
            ]
        );
    }

    #[test]
    fn paste_mainline_pasted_custom_tags_win() {
        let buffer = ann(vec![mv("e4", "e2e4"), mv("e5", "e7e5")]);
        let pasted = concat!(
            "[White \"P\"][Black \"Q\"][Event \"E\"]\n[Annotator \"Someone\"]\n\n",
            "1. e4 c5 2. Nf3 1-0\n"
        );
        let tags = buf_tags();
        let buffer_customs = vec![
            ("Annotator".to_string(), "Old".to_string()),
            ("PuzzleID".to_string(), "42".to_string()),
        ];
        let mut req = request(&buffer, &tags, pasted, PasteMode::Mainline);
        req.buffer_custom_tags = &buffer_customs;
        let out = apply_paste(req).unwrap();
        let PasteOutcome::Applied { data } = out else {
            panic!("expected applied");
        };
        // Pasted wins the shared name; buffer-only names survive.
        assert_eq!(
            data.tags.custom_tags,
            vec![
                ("Annotator".to_string(), "Someone".to_string()),
                ("PuzzleID".to_string(), "42".to_string()),
            ]
        );
    }

    #[test]
    fn paste_variation_keeps_buffer_custom_tags() {
        let buffer = ann(vec![mv("e4", "e2e4"), mv("e5", "e7e5")]);
        let pasted = concat!(
            "[White \"P\"][Black \"Q\"][Event \"E\"]\n[Annotator \"Var\"]\n\n",
            "1. e4 c5 2. Nf3 1-0\n"
        );
        let tags = buf_tags();
        let buffer_customs = vec![("Annotator".to_string(), "Buffer".to_string())];
        let mut req = request(&buffer, &tags, pasted, PasteMode::Variation);
        req.buffer_custom_tags = &buffer_customs;
        let out = apply_paste(req).unwrap();
        let PasteOutcome::Applied { data } = out else {
            panic!("expected applied");
        };
        // The pasted branch becomes a variation; the buffer headers win.
        assert_eq!(data.tags.custom_tags, buffer_customs);
    }

    #[test]
    fn paste_into_different_position_replaces_custom_tags() {
        let buffer = ann(vec![mv("e4", "e2e4")]);
        let fen = "r1bqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
        let pasted = format!(
            concat!(
                "[FEN \"{fen}\"][SetUp \"1\"]\n[White \"P\"][Black \"Q\"][Event \"E\"]\n",
                "[Annotator \"New\"]\n\n1. d4 d5 1-0\n"
            ),
            fen = fen
        );
        let tags = buf_tags();
        let buffer_customs = vec![
            ("Annotator".to_string(), "Old".to_string()),
            ("PuzzleID".to_string(), "99".to_string()),
        ];
        let mut req = request(&buffer, &tags, &pasted, PasteMode::Mainline);
        req.buffer_custom_tags = &buffer_customs;
        let out = apply_paste(req).unwrap();
        let PasteOutcome::Applied { data } = out else {
            panic!("expected applied");
        };
        assert_eq!(data.initial_fen, fen);
        assert_eq!(
            data.tags.custom_tags,
            vec![
                ("Annotator".to_string(), "New".to_string()),
                ("PuzzleID".to_string(), "99".to_string()),
            ]
        );
    }

    #[test]
    fn pasted_prefix_keeps_moves() {
        let buffer = ann(vec![mv("e4", "e2e4"), mv("e5", "e7e5"), mv("Nf3", "g1f3")]);
        let pasted = "[White \"New\"]\n\n1. e4 e5 1-0\n";
        let out = apply_paste(request(&buffer, &buf_tags(), pasted, PasteMode::Auto)).unwrap();
        let PasteOutcome::Applied { data } = out else {
            panic!("expected applied");
        };
        let merged = applied(*data.clone());
        assert_eq!(merged.moves.len(), 3);
        // Empty buffer event was not touched; White is a buffer tag (wins).
        assert_eq!(data.tags.white, "Alice");
    }

    #[test]
    fn conflict_reports_and_needs_choice() {
        let buffer = ann(vec![mv("e4", "e2e4"), mv("e5", "e7e5"), mv("Nf3", "g1f3")]);
        let pasted = "[White \"A\"]\n[Black \"B\"]\n\n1. e4 c5 2. Nf3 1-0\n";
        let out = apply_paste(request(&buffer, &buf_tags(), pasted, PasteMode::Auto)).unwrap();
        let PasteOutcome::Conflict {
            ply,
            buffer_san,
            pasted_san,
            can_insert_variation,
        } = out
        else {
            panic!("expected conflict");
        };
        assert_eq!(ply, 1);
        assert_eq!(buffer_san, "e5");
        assert_eq!(pasted_san, "c5");
        assert!(can_insert_variation);
    }

    #[test]
    fn conflict_mainline_replaces_and_saves_old_line_as_variation() {
        let buffer = ann(vec![mv("e4", "e2e4"), mv("e5", "e7e5"), mv("Nf3", "g1f3")]);
        let pasted = "[White \"Pasted W\"]\n[Event \"Pasted Event\"]\n\n1. e4 c5 2. Nf3 1-0\n";
        let out = apply_paste(request(&buffer, &buf_tags(), pasted, PasteMode::Mainline)).unwrap();
        let PasteOutcome::Applied { data } = out else {
            panic!("expected applied");
        };
        let merged = applied(*data.clone());
        assert_eq!(merged.moves.len(), 3);
        assert_eq!(merged.moves[0].uci, "e2e4");
        assert_eq!(merged.moves[1].uci, "c7c5");
        assert_eq!(merged.moves[2].uci, "g1f3");
        // Old buffer line e5 Nf3 becomes a variation of c5.
        let variations = &merged.moves[1].variations;
        assert_eq!(variations.len(), 1);
        assert_eq!(variations[0].len(), 2);
        assert_eq!(variations[0][0].uci, "e7e5");
        assert_eq!(variations[0][1].uci, "g1f3");
        // The demoted line gets the previous game's reference appended to its
        // last move, like a paste-as-variation does for the pasted line.
        assert_eq!(
            variations[0][1].comment.as_deref(),
            Some("Alice - Bob, Buffer Event, 1-0")
        );
        // Pasted non-empty tags overwrite the buffer's.
        assert_eq!(data.tags.white, "Pasted W");
        assert_eq!(data.tags.event, "Pasted Event");
        // No source comment on the new mainline's last move.
        assert!(merged.moves[2].comment.is_none());
    }

    #[test]
    fn conflict_variation_keeps_mainline_and_appends_source_comment() {
        let buffer = ann(vec![mv("e4", "e2e4"), mv("e5", "e7e5"), mv("Nf3", "g1f3")]);
        let pasted = "[White \"Alice\"]\n[Black \"Bob\"]\n[Event \"Test\"]\n[Site \"Home\"]\n[Date \"2026.01.15\"]\n[Result \"1-0\"]\n\n1. e4 c5 2. Nf3 Nc6 1-0\n";
        let out = apply_paste(request(&buffer, &buf_tags(), pasted, PasteMode::Variation)).unwrap();
        let PasteOutcome::Applied { data } = out else {
            panic!("expected applied");
        };
        let merged = applied(*data.clone());
        // Mainline unchanged.
        assert_eq!(merged.moves.len(), 3);
        assert_eq!(merged.moves[1].uci, "e7e5");
        // Pasted line attached as a variation of e5.
        let var = &merged.moves[1].variations;
        assert_eq!(var.len(), 1);
        assert_eq!(var[0].len(), 3);
        assert_eq!(var[0][0].uci, "c7c5");
        assert_eq!(var[0][2].uci, "b8c6");
        // Source comment on the last move of the pasted mainline.
        assert_eq!(
            var[0][2].comment.as_deref(),
            Some("Alice - Bob, Test, Home, 2026, 1-0")
        );
        // Headers untouched.
        assert_eq!(data.tags.white, "Alice");
        assert_eq!(data.tags.event, "Buffer Event");
    }

    #[test]
    fn source_comment_omits_missing_parts() {
        let buffer = ann(vec![mv("e4", "e2e4"), mv("e5", "e7e5")]);
        let pasted = "[White \"Only White\"]\n\n1. e4 d5 1/2-1/2\n";
        let out = apply_paste(request(&buffer, &buf_tags(), pasted, PasteMode::Variation)).unwrap();
        let PasteOutcome::Applied { data } = out else {
            panic!("expected applied");
        };
        let merged = applied(*data);
        assert_eq!(
            merged.moves[1].variations[0]
                .last()
                .unwrap()
                .comment
                .as_deref(),
            Some("Only White, 1/2-1/2")
        );
    }

    #[test]
    fn blank_pasted_tags_do_not_overwrite_in_mainline_mode() {
        let buffer = ann(vec![mv("e4", "e2e4"), mv("e5", "e7e5")]);
        let pasted = "[White \"\"]\n[Event \"\"]\n\n1. e4 c5 1-0\n";
        let out = apply_paste(request(&buffer, &buf_tags(), pasted, PasteMode::Mainline)).unwrap();
        let PasteOutcome::Applied { data } = out else {
            panic!("expected applied");
        };
        assert_eq!(data.tags.white, "Alice");
        assert_eq!(data.tags.event, "Buffer Event");
    }

    #[test]
    fn fill_placeholder_result_and_date_from_pasted() {
        // Buffer has unknown result / all-unknown date; pasted fills them.
        let buffer = ann(vec![mv("e4", "e2e4")]);
        let tags = GameTags {
            white: Some("Alice".into()),
            black: Some("Bob".into()),
            white_elo: None,
            black_elo: None,
            event: Some("".into()),
            site: None,
            date: Some(GameDate {
                year: None,
                month: None,
                day: None,
            }),
            round: None,
            result: Some(GameResult::Unknown),
        };
        let pasted = "[Date \"2025.03.02\"]\n[Result \"0-1\"]\n\n1. e4 e5 0-1\n";
        let out = apply_paste(request(&buffer, &tags, pasted, PasteMode::Auto)).unwrap();
        let PasteOutcome::Applied { data } = out else {
            panic!("expected applied");
        };
        assert_eq!(data.tags.date, "2025.03.02");
        assert_eq!(data.tags.result, "0-1");
    }

    #[test]
    fn different_fen_conflict_at_root_variation_disabled() {
        let buffer = ann(vec![mv("e4", "e2e4")]);
        let pasted = "[FEN \"rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1\"]\n[White \"A\"]\n[Black \"B\"]\n\n1. d4 d5 *\n";
        // Same FEN, diverges at first move: variation is allowed.
        let out = apply_paste(request(&buffer, &buf_tags(), pasted, PasteMode::Auto)).unwrap();
        let PasteOutcome::Conflict {
            ply,
            can_insert_variation,
            ..
        } = out
        else {
            panic!("expected conflict");
        };
        assert_eq!(ply, 0);
        assert!(can_insert_variation);

        // Different FEN: variation disabled.
        let pasted2 = "[FEN \"rnbqkbnr/ppp1pppp/8/3p4/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 2\"]\n[White \"A\"]\n[Black \"B\"]\n\n1. c4 *\n";
        let out2 = apply_paste(request(&buffer, &buf_tags(), pasted2, PasteMode::Auto)).unwrap();
        let PasteOutcome::Conflict {
            ply,
            can_insert_variation,
            ..
        } = out2
        else {
            panic!("expected conflict");
        };
        assert_eq!(ply, 0);
        assert!(!can_insert_variation);

        // And variation mode is rejected outright.
        assert!(apply_paste(request(&buffer, &buf_tags(), pasted2, PasteMode::Variation)).is_err());
    }

    #[test]
    fn different_fen_mainline_replaces_buffer() {
        let buffer = ann(vec![mv("e4", "e2e4"), mv("e5", "e7e5")]);
        let fen = "rnbqkbnr/ppp1pppp/8/3p4/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 2";
        let pasted =
            format!("[FEN \"{fen}\"]\n[White \"New White\"]\n[Event \"New Event\"]\n\n1. c4 *\n");
        let out = apply_paste(request(&buffer, &buf_tags(), &pasted, PasteMode::Mainline)).unwrap();
        let PasteOutcome::Applied { data } = out else {
            panic!("expected applied");
        };
        assert_eq!(data.initial_fen, fen);
        assert_eq!(data.tags.white, "New White");
        assert_eq!(data.tags.event, "New Event");
        let merged = applied(*data);
        assert_eq!(merged.moves.len(), 1);
        assert_eq!(merged.moves[0].uci, "c2c4");
    }

    #[test]
    fn variation_depth_limit() {
        let buffer = ann(vec![mv("e4", "e2e4"), mv("e5", "e7e5")]);
        // Diverges at the first move; nested variations 4 deep -> allowed.
        let ok = "[White \"A\"]\n\n1. d4 (1. c4 (1. Nf3 (1. g3))) d5 *\n";
        let out = apply_paste(request(&buffer, &buf_tags(), ok, PasteMode::Auto)).unwrap();
        let PasteOutcome::Conflict {
            can_insert_variation,
            ..
        } = out
        else {
            panic!("expected conflict");
        };
        assert!(can_insert_variation);

        // 5 deep -> rejected.
        let too_deep = "[White \"A\"]\n\n1. d4 (1. c4 (1. Nf3 (1. g3 (1. b3)))) d5 *\n";
        let out = apply_paste(request(&buffer, &buf_tags(), too_deep, PasteMode::Auto)).unwrap();
        let PasteOutcome::Conflict {
            can_insert_variation,
            ..
        } = out
        else {
            panic!("expected conflict");
        };
        assert!(!can_insert_variation);

        // Applying variation mode anyway is refused by the depth check.
        let err = apply_paste(request(
            &buffer,
            &buf_tags(),
            too_deep,
            PasteMode::Variation,
        ))
        .unwrap_err();
        assert!(err.to_string().contains("maximum depth"), "{err}");
    }

    #[test]
    fn initial_comment_replaced_only_on_mainline() {
        let mut buffer = ann(vec![mv("e4", "e2e4"), mv("e5", "e7e5")]);
        buffer.initial_comment = Some("buffer comment".into());
        // Conflicts at ply 1.
        let pasted = "[White \"A\"]\n[Black \"B\"]\n\n{pasted comment} 1. e4 c5 1-0\n";
        let out = apply_paste(request(&buffer, &buf_tags(), pasted, PasteMode::Mainline)).unwrap();
        let PasteOutcome::Applied { data } = out else {
            panic!("expected applied");
        };
        assert_eq!(data.initial_comment.as_deref(), Some("pasted comment"));

        let out2 =
            apply_paste(request(&buffer, &buf_tags(), pasted, PasteMode::Variation)).unwrap();
        let PasteOutcome::Applied { data } = out2 else {
            panic!("expected applied");
        };
        assert_eq!(data.initial_comment.as_deref(), Some("buffer comment"));

        // A plain extension never touches the buffer's initial comment.
        let ext = "[White \"A\"]\n[Black \"B\"]\n\n{pasted comment} 1. e4 e5 2. Nf3 1-0\n";
        let out3 = apply_paste(request(&buffer, &buf_tags(), ext, PasteMode::Auto)).unwrap();
        let PasteOutcome::Applied { data } = out3 else {
            panic!("expected applied");
        };
        assert_eq!(data.initial_comment.as_deref(), Some("buffer comment"));
    }

    #[test]
    fn serialize_copy_output() {
        let moves = ann(vec![mv("e4", "e2e4"), mv("e5", "e7e5")]);
        let out = serialize_buffer_to_pgn(
            &[("Custom".to_string(), "keep".to_string())],
            &buf_tags(),
            STD_FEN,
            None,
            &moves,
        )
        .unwrap();
        assert!(out.contains("[Event \"Buffer Event\"]\n"), "{out}");
        assert!(out.contains("[Custom \"keep\"]\n"), "{out}");
        assert!(out.contains("1. e4 e5 1-0\n"), "{out}");
    }

    #[test]
    fn annotations_survive_extension() {
        // A NAG on a buffer move and a pasted variation both survive extension.
        let mut e4 = mv("e4", "e2e4");
        e4.nags = vec![1];
        let buffer = ann(vec![e4, mv("e5", "e7e5")]);
        let pasted = "[White \"A\"]\n[Black \"B\"]\n\n1. e4 e5 2. Nf3 (2. Nc3) 1-0\n";
        let out = apply_paste(request(&buffer, &buf_tags(), pasted, PasteMode::Auto)).unwrap();
        let PasteOutcome::Applied { data } = out else {
            panic!("expected applied");
        };
        let merged = applied(*data);
        assert_eq!(normalize_nags(merged.moves[0].nags.clone()), vec![1]);
        assert_eq!(merged.moves.len(), 3);
        assert_eq!(merged.moves[2].variations.len(), 1);
        assert_eq!(merged.moves[2].variations[0][0].uci, "b1c3");
    }

    #[test]
    fn identity_hashes_are_order_and_format_insensitive() {
        let a = "[Event \"A\"]\n[White \"W\"]\n[Black \"B\"]\n\n1. e4 e5 1-0\n";
        let b = "[Event \"B\"]\n[White \"W\"]\n[Black \"B\"]\n\n1. e4 e5 1-0\n";
        let c = "[Event \"C\"]\n[White \"W\"]\n[Black \"B\"]\n\n1. e4 c5 1-0\n";

        let ha = pgn_identity_hashes(a).unwrap();
        let hb = pgn_identity_hashes(b).unwrap();
        let hc = pgn_identity_hashes(c).unwrap();
        // Same players/year/moves -> same identity even with different event.
        assert_eq!(ha, hb);
        // Different moves -> different identity.
        assert_ne!(ha, hc);
        assert_ne!(hb, hc);
        // Reordered games produce the same set.
        let both = format!("{a}\n\n{b}");
        let reversed = format!("{b}\n\n{a}");
        let mut s1 = pgn_identity_hashes(&both).unwrap();
        let mut s2 = pgn_identity_hashes(&reversed).unwrap();
        s1.sort_unstable();
        s2.sort_unstable();
        assert_eq!(s1, s2);
        // Invalid text yields no games rather than an error.
        assert!(pgn_identity_hashes("not a pgn at all").unwrap().is_empty());
    }
}
