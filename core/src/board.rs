use std::collections::HashMap;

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

    pub fn try_move(&mut self, uci: &str) -> Result<MoveResult> {
        let um: UciMove = uci.parse()?;
        let m = um.to_move(&self.0)?;
        let san = San::from_move(&self.0, m).to_string();
        self.0.play_unchecked(m);
        Ok(MoveResult {
            fen: self.fen(),
            turn_color: self.turn_color(),
            is_check: self.is_check(),
            legal_moves: self.legal_moves_map(),
            san,
        })
    }

    pub fn hash(&self) -> u64 {
        self.0.zobrist_hash::<shakmaty::zobrist::Zobrist64>(shakmaty::EnPassantMode::Legal).0
    }

    pub fn fen(&self) -> String {
        Fen::from_position(&self.0, shakmaty::EnPassantMode::Legal).to_string()
    }

    pub fn turn_color(&self) -> Color {
        match self.0.turn() {
            shakmaty::Color::White => Color::White,
            shakmaty::Color::Black => Color::Black,
        }
    }

    pub fn is_check(&self) -> bool {
        self.0.is_check()
    }

    pub fn legal_moves_map(&self) -> HashMap<String, Vec<String>> {
        let mut map: HashMap<String, Vec<String>> = HashMap::new();
        for m in self.0.legal_moves() {
            if let Some(from_sq) = m.from() {
                let to_sq = m.to();
                map.entry(crate::types::square_name(Square(from_sq as u8)))
                    .or_default()
                    .push(crate::types::square_name(Square(to_sq as u8)));
            }
        }
        map
    }

    pub fn san_for_uci(&self, uci: &str) -> Result<String> {
        let um: UciMove = uci.parse()?;
        let m = um.to_move(&self.0)?;
        let san = San::from_move(&self.0, m);
        Ok(san.to_string())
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

pub struct MoveResult {
    pub fen: String,
    pub turn_color: Color,
    pub is_check: bool,
    pub legal_moves: HashMap<String, Vec<String>>,
    pub san: String,
}
