use std::{ops::ControlFlow, path::Path};

use pgn_reader::{Reader, SanPlus, Visitor};

use super::board::BoardState;
use crate::types::GameTags;
#[allow(unused_imports)]
use crate::types::{GameDate, GameResult};
use crate::{ChessBrowserError, Result};

pub(crate) struct GameMove {
    pub san: String,
    pub uci: String,
    pub fen: String,
    pub hash: u64,
}

struct CollectedGame {
    pub moves: Vec<GameMove>,
    pub initial_fen: String,
    pub initial_hash: u64,
}

struct MoveCollector {
    board: Option<BoardState>,
    game_result: Option<CollectedGame>,
    tags: GameTags,
    error: Option<String>,
}

#[derive(Default)]
struct VisitorTags {
    fen: Option<String>,
    game_tags: GameTags,
}

impl MoveCollector {
    fn new() -> Self {
        Self {
            board: None,
            game_result: None,
            tags: GameTags::default(),
            error: None,
        }
    }
}

impl Visitor for MoveCollector {
    type Tags = VisitorTags;
    type Movetext = ();
    type Output = Result<GameWithMoves>;

    fn begin_tags(&mut self) -> ControlFlow<Self::Output, Self::Tags> {
        ControlFlow::Continue(VisitorTags::default())
    }

    fn tag(
        &mut self,
        tags: &mut Self::Tags,
        name: &[u8],
        value: pgn_reader::RawTag<'_>,
    ) -> ControlFlow<Self::Output> {
        let value_str = String::from_utf8_lossy(value.as_bytes());

        match name {
            b"FEN" => {
                let fen_str = value_str.trim().to_string();
                match BoardState::new(Some(&fen_str)) {
                    Ok(_) => tags.fen = Some(fen_str),
                    Err(e) => {
                        eprintln!("Warning: invalid FEN tag '{fen_str}': {e}, using standard start position");
                        tags.fen = None;
                    }
                }
            }
            b"White"    => { tags.game_tags.white     = Some(value_str.trim().to_string()); }
            b"Black"    => { tags.game_tags.black     = Some(value_str.trim().to_string()); }
            b"WhiteElo" => { tags.game_tags.white_elo = value_str.trim().parse().ok(); }
            b"BlackElo" => { tags.game_tags.black_elo = value_str.trim().parse().ok(); }
            b"Event"    => { tags.game_tags.event     = Some(value_str.trim().to_string()); }
            b"Site"     => { tags.game_tags.site      = Some(value_str.trim().to_string()); }
            b"Date"     => { tags.game_tags.date      = value_str.trim().parse().ok(); }
            b"Round"    => { tags.game_tags.round     = Some(value_str.trim().to_string()); }
            b"Result"   => { tags.game_tags.result    = value_str.trim().parse().ok(); }
            _           => {}
        }

        ControlFlow::Continue(())
    }

    fn begin_movetext(
        &mut self,
        tags: Self::Tags,
    ) -> ControlFlow<Self::Output, Self::Movetext> {
        let board = match BoardState::new(tags.fen.as_deref()) {
            Ok(pos) => pos,
            Err(e) => {
                self.error = Some(format!("Failed to initialize board from FEN: {e}"));
                return ControlFlow::Break(Err(ChessBrowserError::from(
                    self.error.clone().unwrap(),
                )));
            }
        };

        let initial_fen = board.fen();
        let initial_hash = board.hash();

        self.board = Some(board);
        self.tags = tags.game_tags;

        self.game_result = Some(CollectedGame {
            moves: Vec::new(),
            initial_fen,
            initial_hash,
        });

        ControlFlow::Continue(())
    }

    fn san(
        &mut self,
        _movetext: &mut Self::Movetext,
        san_plus: SanPlus,
    ) -> ControlFlow<Self::Output> {
        let san_str = san_plus.san.to_string();

        let board = self.board.as_mut().unwrap();
        let game_result = self.game_result.as_mut().unwrap();

        let uci = match board.apply_san_with_uci(&san_str) {
            Ok(uci) => uci,
            Err(e) => {
                let msg = format!("Failed to apply move '{san_str}': {e}");
                self.error = Some(msg.clone());
                return ControlFlow::Break(Err(ChessBrowserError::from(msg)));
            }
        };

        game_result.moves.push(GameMove {
            san: san_str,
            uci,
            fen: board.fen(),
            hash: board.hash(),
        });

        ControlFlow::Continue(())
    }

    fn end_game(&mut self, _movetext: Self::Movetext) -> Self::Output {
        if let Some(err) = self.error.take() {
            Err(ChessBrowserError::from(err))
        } else {
            let result = self.game_result.take().unwrap();
            Ok(GameWithMoves {
                moves:        result.moves,
                initial_fen:  result.initial_fen,
                initial_hash: result.initial_hash,
                tags:         std::mem::take(&mut self.tags),
            })
        }
    }
}

pub(crate) struct GameWithMoves {
    pub moves: Vec<GameMove>,
    pub initial_fen: String,
    pub initial_hash: u64,
    pub tags: GameTags,
}

pub(crate) fn collect_games(path: &Path) -> Result<(Vec<GameWithMoves>, Vec<(usize, String)>)> {
    let file = std::fs::File::open(path)?;
    let mut reader = Reader::new(file);
    let mut visitor = MoveCollector::new();
    let mut games = Vec::new();
    let mut errors = Vec::new();

    loop {
        let outcome = reader.read_game(&mut visitor);
        match outcome {
            Ok(None) => break,
            Ok(Some(Ok(game_with_moves))) => {
                games.push(game_with_moves);
            }
            Ok(Some(Err(_))) => {
                let game_number = games.len() + 1;
                let err_msg = visitor.error.take().unwrap_or_else(|| "unknown error".to_string());
                errors.push((game_number, err_msg));
            }
            Err(e) => {
                return Err(e.into());
            }
        }
    }

    Ok((games, errors))
}

pub(crate) fn game_hash(moves: &[GameMove]) -> u64 {
    let mut buf = String::new();
    for m in moves {
        buf.push_str(&m.uci);
    }
    xxhash_rust::xxh3::xxh3_64(buf.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    static TEST_COUNTER: AtomicU32 = AtomicU32::new(0);

    fn write_pgn(content: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join("chess_browser_test");
        std::fs::create_dir_all(&dir).unwrap();
        let n = TEST_COUNTER.fetch_add(1, Ordering::SeqCst);
        let path = dir.join(format!("test_{n}.pgn"));
        std::fs::write(&path, content).unwrap();
        path
    }

    #[test]
    fn test_round_trip_all_tags() {
        let pgn = r#"[Event "Test Event"]
[Site "Test Site"]
[Date "2023.05.14"]
[Round "1"]
[White "Player White"]
[Black "Player Black"]
[WhiteElo "2500"]
[BlackElo "2400"]
[Result "1-0"]

1. e4 e5 2. Nf3 Nc6 1-0
"#;
        let path = write_pgn(pgn);
        let (games, errors) = collect_games(&path).unwrap();
        assert_eq!(errors.len(), 0);
        assert_eq!(games.len(), 1);

        let g = &games[0];
        assert_eq!(g.tags.event.as_deref(), Some("Test Event"));
        assert_eq!(g.tags.site.as_deref(), Some("Test Site"));
        assert_eq!(g.tags.date, Some(GameDate { year: Some(2023), month: Some(5), day: Some(14) }));
        assert_eq!(g.tags.round.as_deref(), Some("1"));
        assert_eq!(g.tags.white.as_deref(), Some("Player White"));
        assert_eq!(g.tags.black.as_deref(), Some("Player Black"));
        assert_eq!(g.tags.white_elo, Some(2500));
        assert_eq!(g.tags.black_elo, Some(2400));
        assert_eq!(g.tags.result, Some(GameResult::WhiteWins));
    }

    #[test]
    fn test_round_trip_missing_tags() {
        let pgn = r#"[Event "Minimal"]
[Date "2023.??.??"]
[White "Only White"]
[Result "1/2-1/2"]

1. d4 d5 1/2-1/2
"#;
        let path = write_pgn(pgn);
        let (games, errors) = collect_games(&path).unwrap();
        assert_eq!(errors.len(), 0);
        assert_eq!(games.len(), 1);

        let g = &games[0];
        assert_eq!(g.tags.event.as_deref(), Some("Minimal"));
        assert_eq!(g.tags.white.as_deref(), Some("Only White"));
        assert_eq!(g.tags.black, None);
        assert_eq!(g.tags.white_elo, None);
        assert_eq!(g.tags.black_elo, None);
        assert_eq!(g.tags.site, None);
        assert_eq!(g.tags.round, None);
        assert_eq!(g.tags.date, Some(GameDate { year: Some(2023), month: None, day: None }));
        assert_eq!(g.tags.result, Some(GameResult::Draw));
    }

    #[test]
    fn test_round_trip_tag_trimming() {
        let pgn = r#"[White "  Spaced Name  "]
[Black "NoSpaces"]
[WhiteElo "  2000  "]
[Result "  1-0  "]

1. e4 e5 1-0
"#;
        let path = write_pgn(pgn);
        let (games, errors) = collect_games(&path).unwrap();
        assert_eq!(errors.len(), 0);
        assert_eq!(games.len(), 1);

        let g = &games[0];
        assert_eq!(g.tags.white.as_deref(), Some("Spaced Name"));
        assert_eq!(g.tags.black.as_deref(), Some("NoSpaces"));
        assert_eq!(g.tags.white_elo, Some(2000));
        assert_eq!(g.tags.result, Some(GameResult::WhiteWins));
    }
}
