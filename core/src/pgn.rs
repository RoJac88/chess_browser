use std::{ops::ControlFlow, path::Path};

use pgn_reader::{Reader, SanPlus, Visitor};

use super::board::BoardState;
use crate::{ChessBrowserError, Result};

pub(crate) struct GameMove {
    pub san: String,
    pub uci: String,
    pub fen: String,
    pub hash: u64,
}

pub(crate) struct GameResult {
    pub moves: Vec<GameMove>,
    pub initial_fen: String,
    pub initial_hash: u64,
}

struct MoveCollector {
    board: Option<BoardState>,
    game_result: Option<GameResult>,
    error: Option<String>,
}

impl MoveCollector {
    fn new() -> Self {
        Self {
            board: None,
            game_result: None,
            error: None,
        }
    }
}

impl Visitor for MoveCollector {
    type Tags = Option<String>;
    type Movetext = ();
    type Output = Result<GameResult>;

    fn begin_tags(&mut self) -> ControlFlow<Self::Output, Self::Tags> {
        ControlFlow::Continue(None)
    }

    fn tag(
        &mut self,
        tags: &mut Self::Tags,
        name: &[u8],
        value: pgn_reader::RawTag<'_>,
    ) -> ControlFlow<Self::Output> {
        if name == b"FEN" {
            let fen_str = String::from_utf8_lossy(value.as_bytes()).to_string();
            match BoardState::new(Some(&fen_str)) {
                Ok(_) => *tags = Some(fen_str),
                Err(e) => {
                    eprintln!("Warning: invalid FEN tag '{fen_str}': {e}, using standard start position");
                    *tags = None;
                }
            }
        }
        ControlFlow::Continue(())
    }

    fn begin_movetext(
        &mut self,
        tags: Self::Tags,
    ) -> ControlFlow<Self::Output, Self::Movetext> {
        let board = match BoardState::new(tags.as_deref()) {
            Ok(pos) => pos,
            Err(e) => {
                self.error = Some(format!("Failed to initialize board from FEN: {e}"));
                return ControlFlow::Break(Err(ChessBrowserError::from(self.error.clone().unwrap())));
            }
        };

        let initial_fen = board.fen();
        let initial_hash = board.hash();

        self.board = Some(board);

        self.game_result = Some(GameResult {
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
            Ok(self.game_result.take().unwrap())
        }
    }
}

pub(crate) struct GameWithMoves {
    pub moves: Vec<GameMove>,
    pub initial_fen: String,
    pub initial_hash: u64,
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
            Ok(Some(Ok(game_result))) => {
                games.push(GameWithMoves {
                    moves: game_result.moves,
                    initial_fen: game_result.initial_fen,
                    initial_hash: game_result.initial_hash,
                });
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
