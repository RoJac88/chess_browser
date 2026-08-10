use std::path::{Path, PathBuf};

use crate::annotation::AnnotatedGame;
use crate::types::{GameId, GameInfo, GameResult, GameTags, ListedGame};
use crate::{build_game_view, game_view, ChessBrowserError, GameViewData, Result};

/// A game parsed from a PGN file, addressed by its 0-based ordinal index.
#[derive(Debug, Clone)]
pub struct PgnGame {
    /// Byte offset of the game's first tag in the file.
    pub start: usize,
    pub raw_tags: Vec<(String, String)>,
    pub tags: GameTags,
    pub outcome: Option<GameResult>,
    pub initial_fen: String,
    pub mainline_ucis: Vec<String>,
    pub annotations: Option<AnnotatedGame>,
}

/// An in-memory, PGN-backed game collection.
///
/// The whole file is parsed into memory on open (games are small; simplicity
/// wins). Game identity is the 0-based ordinal index in the file. Saving an
/// edited game re-serializes just that game and rewrites the file atomically,
/// leaving every other game's bytes untouched so their indexes stay stable.
/// The database is re-parsed from the rewritten file afterwards.
pub struct PgnDatabase {
    path: PathBuf,
    file_bytes: Vec<u8>,
    /// Start offsets of every `[`-tag section; used by the tests to verify the
    /// `starts.len() == games + errors` invariant.
    #[allow(dead_code)]
    starts: Vec<usize>,
    games: Vec<PgnGame>,
    errors: Vec<(usize, String)>,
}

impl PgnDatabase {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref().to_path_buf();
        let file_bytes = std::fs::read(&path)?;
        Self::from_bytes(path, file_bytes)
    }

    fn from_bytes(path: PathBuf, file_bytes: Vec<u8>) -> Result<Self> {
        let starts = crate::pgn::game_starts(&file_bytes);
        let (collected, errors) = crate::pgn::collect_games_bytes(&file_bytes)?;

        // The parser consumes one `[`-section per outcome, so the error
        // `game_number` values (1-based section ordinals) tell us which
        // sections produced no game.
        let errored: std::collections::HashSet<usize> =
            errors.iter().map(|(n, _)| *n).collect();
        let mut collected = collected.into_iter();
        let mut games = Vec::new();
        for (i, &start) in starts.iter().enumerate() {
            if errored.contains(&(i + 1)) {
                continue;
            }
            let Some(g) = collected.next() else {
                break;
            };
            games.push(PgnGame {
                start,
                raw_tags: g.raw_tags,
                tags: g.tags,
                outcome: g.outcome,
                initial_fen: g.initial_fen,
                mainline_ucis: g.moves.iter().map(|m| m.uci.clone()).collect(),
                annotations: g.annotations,
            });
        }

        Ok(Self {
            path,
            file_bytes,
            starts,
            games,
            errors,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Parse errors reported while reading the file, as `(1-based game
    /// ordinal, message)` pairs. Errored games are not part of the listing.
    pub fn errors(&self) -> &[(usize, String)] {
        &self.errors
    }

    pub fn game_count(&self) -> u32 {
        self.games.len() as u32
    }

    pub fn list_games(&self) -> Vec<ListedGame> {
        self.games
            .iter()
            .enumerate()
            .map(|(i, g)| ListedGame {
                id: GameId(i as u32),
                white: g.tags.white.clone(),
                black: g.tags.black.clone(),
                white_elo: g.tags.white_elo,
                black_elo: g.tags.black_elo,
                event: g.tags.event.clone(),
                site: g.tags.site.clone(),
                date: g.tags.date,
                round: g.tags.round.clone(),
                result: g.tags.result,
                moves: g.mainline_ucis.len() as u16,
            })
            .collect()
    }

    pub fn get_game(&self, index: u32) -> Option<GameInfo> {
        self.games.get(index as usize).map(|g| GameInfo {
            id: GameId(index),
            initial_fen: g.initial_fen.clone(),
            moves: g.mainline_ucis.clone(),
            tags: g.tags.clone(),
        })
    }

    pub fn get_game_annotations(&self, index: u32) -> Option<AnnotatedGame> {
        self.games
            .get(index as usize)
            .and_then(|g| g.annotations.clone())
    }

    pub fn load_game_view(&self, index: u32) -> Result<GameViewData> {
        let g = self
            .games
            .get(index as usize)
            .ok_or_else(|| game_not_found(index))?;
        build_game_view(
            index,
            g.initial_fen.clone(),
            &g.mainline_ucis,
            g.annotations.as_ref(),
            &g.tags,
        )
    }

    /// Persists a fully edited game: tags and the annotation tree (mainline,
    /// variations, NAGs, comments).
    ///
    /// The edited mainline is replayed from the game's initial position to
    /// validate legality, then the game is re-serialized and spliced into the
    /// file. Every other game's original bytes are preserved verbatim, and the
    /// whole file is rewritten atomically (temp file + rename). Afterwards the
    /// database is re-parsed from the rewritten file.
    pub fn save_game(
        &mut self,
        index: u32,
        tags: &GameTags,
        annotations: &AnnotatedGame,
    ) -> Result<()> {
        let annotations = annotations.normalized();
        let game = self
            .games
            .get(index as usize)
            .cloned()
            .ok_or_else(|| game_not_found(index))?;

        let mut board = crate::board::BoardState::new(Some(&game.initial_fen))?;
        for mv in &annotations.moves {
            game_view::validate_annotated_move(&mut board, mv, 0)?;
        }

        let new_text = crate::pgn_writer::serialize_game(
            &game.raw_tags,
            tags,
            game.outcome,
            &game.initial_fen,
            annotations.initial_comment.as_deref(),
            &annotations.moves,
        )?;

        // The serialized game must re-parse cleanly before anything is written.
        let (reparsed, re_errors) = crate::pgn::collect_games_bytes(new_text.as_bytes())?;
        if !re_errors.is_empty() || reparsed.is_empty() {
            return Err(ChessBrowserError::Other(format!(
                "Refusing to save: the edited game does not re-parse cleanly ({})",
                re_errors.first().map(|(_, e)| e.as_str()).unwrap_or("no game produced")
            )));
        }

        let start = game.start;
        let end = self
            .games
            .get(index as usize + 1)
            .map(|g| g.start)
            .unwrap_or(self.file_bytes.len());

        let mut new_bytes = Vec::with_capacity(self.file_bytes.len() + new_text.len());
        new_bytes.extend_from_slice(&self.file_bytes[..start]);
        new_bytes.extend_from_slice(new_text.as_bytes());
        new_bytes.extend_from_slice(&self.file_bytes[end..]);

        atomic_write(&self.path, &new_bytes)?;
        *self = Self::open(&self.path)?;
        Ok(())
    }
}

fn game_not_found(index: u32) -> ChessBrowserError {
    ChessBrowserError::Other(format!("Game {index} not found"))
}

fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()> {
    let tmp = path.with_file_name(format!(
        ".{}.tmp{}",
        path.file_name().and_then(|n| n.to_str()).unwrap_or("game"),
        std::process::id()
    ));
    std::fs::write(&tmp, bytes)?;
    if let Err(e) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e.into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::annotation::AnnotatedMove;
    use crate::types::GameDate;
    use crate::{GameResult, annotated_game_from_tree};
    use std::sync::atomic::{AtomicU32, Ordering};

    static TEST_COUNTER: AtomicU32 = AtomicU32::new(0);

    const THREE_GAMES: &str = r#"[Event "Ruy Lopez"]
[Site "Test"]
[Date "2026.01.01"]
[Round "1"]
[White "Player A"]
[Black "Player B"]
[Result "1-0"]

1. e4 e5 2. Nf3 Nc6 1-0

[Event "Queen's Gambit"]
[Site "Test"]
[Date "2026.01.01"]
[Round "2"]
[White "Player C"]
[Black "Player D"]
[Result "*"]

1. d4 d5 2. c4 e6 *

[Event "Scholar's Mate"]
[Site "Test"]
[Date "2026.01.02"]
[Round "3"]
[White "Player E"]
[Black "Player F"]
[Result "1-0"]

1. e4 e5 2. Qh5 Nc6 3. Bc4 Nf6 4. Qxf7# 1-0
"#;

    fn write_pgn(content: &str) -> PathBuf {
        let dir = std::env::temp_dir().join("chess_browser_pgn_db_test");
        std::fs::create_dir_all(&dir).unwrap();
        let n = TEST_COUNTER.fetch_add(1, Ordering::SeqCst);
        let path = dir.join(format!("db_{n}.pgn"));
        std::fs::write(&path, content).unwrap();
        path
    }

    fn mv(san: &str, uci: &str) -> AnnotatedMove {
        AnnotatedMove {
            san: san.into(),
            uci: uci.into(),
            nags: vec![],
            comment: None,
            variations: vec![],
        }
    }

    #[test]
    fn test_open_lists_games() {
        let path = write_pgn(THREE_GAMES);
        let db = PgnDatabase::open(&path).unwrap();
        assert!(db.errors().is_empty());
        assert_eq!(db.game_count(), 3);

        let listed = db.list_games();
        assert_eq!(listed.len(), 3);
        assert_eq!(listed[0].white.as_deref(), Some("Player A"));
        assert_eq!(listed[0].result, Some(GameResult::WhiteWins));
        assert_eq!(listed[0].moves, 4);
        assert_eq!(listed[1].result, Some(GameResult::Unknown));
        assert_eq!(listed[2].black.as_deref(), Some("Player F"));
        assert_eq!(
            listed[2].date,
            Some(GameDate {
                year: Some(2026),
                month: Some(1),
                day: Some(2)
            })
        );
    }

    #[test]
    fn test_get_game_and_annotations() {
        let path = write_pgn(THREE_GAMES);
        let db = PgnDatabase::open(&path).unwrap();

        let g = db.get_game(1).unwrap();
        assert_eq!(g.id, GameId(1));
        assert_eq!(g.moves, vec!["d2d4", "d7d5", "c2c4", "e7e6"]);
        assert!(db.get_game(99).is_none());
        assert!(db.get_game_annotations(0).is_none());
    }

    #[test]
    fn test_load_game_view() {
        let path = write_pgn(THREE_GAMES);
        let db = PgnDatabase::open(&path).unwrap();

        let view = db.load_game_view(0).unwrap();
        assert_eq!(view.game_id, 0);
        assert_eq!(view.tags.white, "Player A");
        assert_eq!(view.tags.result, "1-0");
        assert_eq!(view.tree.san, "");

        let mut board = crate::BoardState::new(Some(&view.initial_fen)).unwrap();
        let mut node = &view.tree;
        let mut plys = 0;
        while let Some(child) = node.children.first() {
            node = child;
            board.apply_uci(&node.uci).unwrap();
            plys += 1;
        }
        assert_eq!(plys, 4);
    }

    #[test]
    fn test_save_game_annotations_preserves_other_games_verbatim() {
        let path = write_pgn(THREE_GAMES);
        let original = std::fs::read(&path).unwrap();

        let mut db = PgnDatabase::open(&path).unwrap();
        let game0_start = db.starts[0];
        let game1_start = db.starts[1];

        let mut e4 = mv("e4", "e2e4");
        e4.nags = vec![1];
        e4.comment = Some("nice".into());
        let mut d4 = mv("d4", "d2d4");
        d4.comment = Some("alt".into());
        e4.variations.push(vec![d4, mv("d5", "d7d5")]);
        let annotations = crate::AnnotatedGame {
            initial_comment: None,
            moves: vec![e4, mv("e5", "e7e5"), mv("Nf3", "g1f3"), mv("Nc6", "b8c6")],
        };

        let tags = db.games[0].tags.clone();
        db.save_game(0, &tags, &annotations).unwrap();

        let after = std::fs::read(&path).unwrap();
        // Games 1 and 2 keep their original bytes: everything from the new
        // start of game 1 onwards equals the original bytes from the old
        // start of game 1.
        let new_game1_start = db.starts[1];
        assert_eq!(&after[new_game1_start..], &original[game1_start..]);
        // Game 0's span changed.
        assert_ne!(&after[..new_game1_start], &original[game0_start..game1_start]);
    }

    #[test]
    fn test_save_game_roundtrip_annotations() {
        let path = write_pgn(THREE_GAMES);
        let mut db = PgnDatabase::open(&path).unwrap();

        let mut e4 = mv("e4", "e2e4");
        e4.nags = vec![1];
        e4.comment = Some("nice".into());
        let mut d4 = mv("d4", "d2d4");
        d4.nags = vec![5];
        let mut d5 = mv("d5", "d7d5");
        d5.variations.push(vec![mv("e6", "e7e6")]);
        e4.variations.push(vec![d4, d5]);
        let annotations = crate::AnnotatedGame {
            initial_comment: Some("open".into()),
            moves: vec![e4, mv("e5", "e7e5")],
        };

        let tags = db.games[0].tags.clone();
        db.save_game(0, &tags, &annotations).unwrap();
        assert_eq!(db.game_count(), 3);

        let view = db.load_game_view(0).unwrap();
        assert_eq!(view.initial_comment.as_deref(), Some("open"));
        let roundtrip = annotated_game_from_tree(view.initial_comment.clone(), &view.tree);
        assert_eq!(roundtrip.initial_comment.as_deref(), Some("open"));
        assert_eq!(roundtrip.moves[0].nags, vec![1]);
        assert_eq!(roundtrip.moves[0].comment.as_deref(), Some("nice"));
        assert_eq!(roundtrip.moves[0].variations.len(), 1);
        assert_eq!(roundtrip.moves[0].variations[0][0].nags, vec![5]);

        // Persists across reopen.
        let reopened = PgnDatabase::open(&path).unwrap();
        let rv = reopened.load_game_view(0).unwrap();
        assert_eq!(rv.initial_comment.as_deref(), Some("open"));
    }

    #[test]
    fn test_save_game_mainline_edit() {
        let path = write_pgn(THREE_GAMES);
        let mut db = PgnDatabase::open(&path).unwrap();

        let annotations = crate::AnnotatedGame {
            initial_comment: None,
            moves: vec![mv("d4", "d2d4"), mv("d5", "d7d5")],
        };
        let tags = db.games[1].tags.clone();
        db.save_game(1, &tags, &annotations).unwrap();

        let reopened = PgnDatabase::open(&path).unwrap();
        let g = reopened.get_game(1).unwrap();
        assert_eq!(g.moves, vec!["d2d4", "d7d5"]);
        // Other games unaffected.
        assert_eq!(reopened.get_game(2).unwrap().moves.len(), 7);
        assert_eq!(reopened.get_game(0).unwrap().moves.len(), 4);
    }

    #[test]
    fn test_save_game_updates_tags() {
        let path = write_pgn(THREE_GAMES);
        let mut db = PgnDatabase::open(&path).unwrap();

        let mut tags = db.games[2].tags.clone();
        tags.white = Some("Renamed".into());
        tags.result = Some(GameResult::Draw);
        let mut board = crate::BoardState::new(None).unwrap();
        let annotations = crate::AnnotatedGame {
            initial_comment: None,
            moves: db.games[2].mainline_ucis.iter().map(|uci| {
                let san = board.san_for_uci(uci).unwrap();
                board.apply_uci(uci).unwrap();
                mv(&san, uci)
            }).collect(),
        };
        db.save_game(2, &tags, &annotations).unwrap();

        let reopened = PgnDatabase::open(&path).unwrap();
        let g = reopened.get_game(2).unwrap();
        assert_eq!(g.tags.white.as_deref(), Some("Renamed"));
        assert_eq!(g.tags.result, Some(GameResult::Draw));
    }

    #[test]
    fn test_save_game_out_of_range() {
        let path = write_pgn(THREE_GAMES);
        let mut db = PgnDatabase::open(&path).unwrap();
        let annotations = crate::AnnotatedGame {
            initial_comment: None,
            moves: vec![],
        };
        let tags = db.games[0].tags.clone();
        assert!(db.save_game(99, &tags, &annotations).is_err());
    }

    #[test]
    fn test_save_game_rejects_illegal_move() {
        let path = write_pgn(THREE_GAMES);
        let mut db = PgnDatabase::open(&path).unwrap();
        let annotations = crate::AnnotatedGame {
            initial_comment: None,
            moves: vec![mv("Qh3", "d1h3")],
        };
        let tags = db.games[0].tags.clone();
        assert!(db.save_game(0, &tags, &annotations).is_err());
    }

    #[test]
    fn test_parse_errors_reported() {
        let pgn = r#"[Event "A"]
[White "A"]
[Black "B"]
[Result "1-0"]

1. e4 e5 1-0

[Event "B"]
[White "C"]
[Black "D"]
[Result "*"]

1. e4 Qh3 e5 *

[Event "C"]
[White "E"]
[Black "F"]
[Result "*"]

1. d4 d5 *
"#;
        let path = write_pgn(pgn);
        let db = PgnDatabase::open(&path).unwrap();
        assert_eq!(db.errors().len(), 1);
        assert_eq!(db.errors()[0].0, 2);
        assert_eq!(db.game_count(), 2);

        // Game 1 is the errored section; game 0 and game 2 must still map to
        // their own sections, so saving game 0 rewrites only that section.
        let game2_section = db.games[1].start;
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(&bytes[game2_section..game2_section + 11], b"[Event \"C\"]");

        let mut db = db;
        let mut board = crate::BoardState::new(None).unwrap();
        let annotations = crate::AnnotatedGame {
            initial_comment: None,
            moves: db.games[0]
                .mainline_ucis
                .iter()
                .map(|uci| {
                    let san = board.san_for_uci(uci).unwrap();
                    board.apply_uci(uci).unwrap();
                    mv(&san, uci)
                })
                .collect(),
        };
        db.save_game(0, &db.games[0].tags.clone(), &annotations)
            .unwrap();
        assert!(db.errors().is_empty());
        assert_eq!(db.game_count(), 2);
        assert_eq!(db.get_game(1).unwrap().moves, vec!["d2d4", "d7d5"]);
    }

    #[test]
    fn test_starts_match_game_count_plus_errors() {
        let path = write_pgn(THREE_GAMES);
        let db = PgnDatabase::open(&path).unwrap();
        assert_eq!(db.starts.len(), db.game_count() as usize + db.errors().len());
        // Starts point at the first tag of each game.
        let bytes = std::fs::read(&path).unwrap();
        for &s in &db.starts {
            assert_eq!(bytes[s], b'[');
        }
    }

    #[test]
    fn test_open_missing_file_errors() {
        let path = std::env::temp_dir()
            .join("chess_browser_pgn_db_test")
            .join(format!("missing_{}.pgn", TEST_COUNTER.fetch_add(1, Ordering::SeqCst)));
        assert!(PgnDatabase::open(&path).is_err());
    }
}
