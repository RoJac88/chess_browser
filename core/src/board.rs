use shakmaty::{fen::Fen, san::San, uci::UciMove, Chess, Position as _};

use crate::types::{Color, PieceType, Square};
use crate::Result;

#[derive(Clone)]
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

    pub fn piece_keys(&self) -> Vec<u64> {
        self.pieces()
            .map(|(piece, color, square)| crate::types::piece_square_key(piece, color, square))
            .collect()
    }

    pub fn pieces(&self) -> impl Iterator<Item = (PieceType, Color, Square)> + '_ {
        let board = self.0.board();
        shakmaty::Square::ALL.iter().filter_map(move |sq| {
            board.piece_at(*sq).map(|p| {
                let piece = match p.role {
                    shakmaty::Role::Pawn => PieceType::Pawn,
                    shakmaty::Role::Knight => PieceType::Knight,
                    shakmaty::Role::Bishop => PieceType::Bishop,
                    shakmaty::Role::Rook => PieceType::Rook,
                    shakmaty::Role::Queen => PieceType::Queen,
                    shakmaty::Role::King => PieceType::King,
                };
                let color = match p.color {
                    shakmaty::Color::White => Color::White,
                    shakmaty::Color::Black => Color::Black,
                };
                (piece, color, Square(*sq as u8))
            })
        })
    }
}
