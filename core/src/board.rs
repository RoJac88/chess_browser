use shakmaty::{fen::Fen, san::San, uci::UciMove, Chess, Position as _};

use crate::Result;

pub struct BoardState(Chess);

impl BoardState {
    pub fn new(fen: Option<&str>) -> Result<Self> {
        let chess = match fen {
            Some(fen_str) => {
                let fen: Fen = fen_str.parse()?;
                fen.into_position(shakmaty::CastlingMode::Standard)?
            }
            None => Chess::default(),
        };
        Ok(Self(chess))
    }

    pub fn apply_san_with_uci(&mut self, san: &str) -> Result<String> {
        let m = san.parse::<San>()?.to_move(&self.0)?;
        self.0.play_unchecked(m);
        let uci = UciMove::from_standard(m);
        Ok(format!("{uci}"))
    }

    pub fn apply_uci(&mut self, uci: &str) -> Result<()> {
        let um: UciMove = uci.parse()?;
        let m = um.to_move(&self.0)?;
        self.0.play_unchecked(m);
        Ok(())
    }

    pub fn hash(&self) -> u64 {
        self.0.zobrist_hash::<shakmaty::zobrist::Zobrist64>(shakmaty::EnPassantMode::Legal).0
    }

    pub fn fen(&self) -> String {
        Fen::from_position(&self.0, shakmaty::EnPassantMode::Legal).to_string()
    }
}

pub fn hash_at_ply(
    initial_fen: &str,
    moves: &[String],
    ply: u32,
) -> Result<u64> {
    let mut board = BoardState::new(Some(initial_fen))?;
    let limit = if ply == 0 { 0 } else { ply as usize };
    for m in moves.iter().take(limit) {
        board.apply_uci(m)?;
    }
    Ok(board.hash())
}
