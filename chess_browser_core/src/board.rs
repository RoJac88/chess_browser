use std::collections::HashMap;

use shakmaty::{CastlingMode, Chess, Position as _, fen::Fen, san::San, uci::UciMove};
use smallvec::SmallVec;

use crate::Result;
use crate::types::{Color, PieceType, Square};

#[derive(Clone)]
pub struct BoardState {
    chess: Chess,
    castling_mode: CastlingMode,
}

impl BoardState {
    pub fn new(fen: Option<&str>) -> Result<Self> {
        let (chess, castling_mode) = match fen {
            Some(fen_str) => {
                let fen: Fen = fen_str.parse()?;
                let setup = fen.clone().into_setup();
                let mode = CastlingMode::detect(&setup);
                (fen.into_position(mode)?, mode)
            }
            None => (Chess::default(), CastlingMode::Standard),
        };
        Ok(Self {
            chess,
            castling_mode,
        })
    }

    pub fn apply_san_with_uci(&mut self, san: &str) -> Result<String> {
        let m = san.parse::<San>()?.to_move(&self.chess)?;
        self.chess.play_unchecked(m);
        let uci = UciMove::from_move(m, self.castling_mode);
        Ok(format!("{uci}"))
    }

    pub fn apply_uci(&mut self, uci: &str) -> Result<()> {
        let um: UciMove = uci.parse()?;
        let m = um.to_move(&self.chess)?;
        self.chess.play_unchecked(m);
        Ok(())
    }

    pub fn try_move(&mut self, uci: &str) -> Result<MoveResult> {
        let um: UciMove = uci.parse()?;
        let m = um.to_move(&self.chess)?;
        let san = San::from_move(&self.chess, m).to_string();
        self.chess.play_unchecked(m);
        Ok(MoveResult {
            fen: self.fen(),
            turn_color: self.turn_color(),
            is_check: self.is_check(),
            legal_moves: self.legal_moves_map(),
            san,
        })
    }

    pub fn hash(&self) -> u64 {
        self.chess
            .zobrist_hash::<shakmaty::zobrist::Zobrist64>(shakmaty::EnPassantMode::Legal)
            .0
    }

    pub fn fen(&self) -> String {
        Fen::from_position(&self.chess, shakmaty::EnPassantMode::Legal).to_string()
    }

    pub fn turn_color(&self) -> Color {
        match self.chess.turn() {
            shakmaty::Color::White => Color::White,
            shakmaty::Color::Black => Color::Black,
        }
    }

    /// 1-based fullmove number (see PGN: a fullmove is a white move and the
    /// following black move).
    pub fn fullmoves(&self) -> u32 {
        self.chess.fullmoves().get()
    }

    pub fn is_check(&self) -> bool {
        self.chess.is_check()
    }

    pub fn legal_moves_map(&self) -> HashMap<String, Vec<String>> {
        let mut map: HashMap<String, Vec<String>> = HashMap::new();
        for m in self.chess.legal_moves() {
            let uci = UciMove::from_move(m, self.castling_mode);
            if let (Some(from_sq), Some(to_sq)) = (uci.from(), uci.to()) {
                map.entry(crate::types::square_name(Square(from_sq as u8)))
                    .or_default()
                    .push(crate::types::square_name(Square(to_sq as u8)));
            }
        }
        map
    }

    pub fn san_for_uci(&self, uci: &str) -> Result<String> {
        let um: UciMove = uci.parse()?;
        let m = um.to_move(&self.chess)?;
        let san = San::from_move(&self.chess, m);
        Ok(san.to_string())
    }

    pub fn piece_keys(&self) -> SmallVec<[u64; 32]> {
        self.pieces()
            .map(|(piece, color, square)| crate::types::piece_square_key(piece, color, square))
            .collect()
    }

    pub fn pieces(&self) -> impl Iterator<Item = (PieceType, Color, Square)> + '_ {
        let board = self.chess.board();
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

    /// True when a piece of the given type and color stands on `square`.
    /// Used by mask-search verification to test individual constraints
    /// without materializing every piece.
    pub fn has_piece(&self, piece: PieceType, color: Color, square: Square) -> bool {
        let role = match piece {
            PieceType::Pawn => shakmaty::Role::Pawn,
            PieceType::Knight => shakmaty::Role::Knight,
            PieceType::Bishop => shakmaty::Role::Bishop,
            PieceType::Rook => shakmaty::Role::Rook,
            PieceType::Queen => shakmaty::Role::Queen,
            PieceType::King => shakmaty::Role::King,
        };
        let shak_color = match color {
            Color::White => shakmaty::Color::White,
            Color::Black => shakmaty::Color::Black,
        };
        self.chess
            .board()
            .piece_at(shakmaty::Square::new(square.0 as u32))
            .is_some_and(|p| p.role == role && p.color == shak_color)
    }
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct MoveResult {
    pub fen: String,
    pub turn_color: Color,
    pub is_check: bool,
    pub legal_moves: HashMap<String, Vec<String>>,
    pub san: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_twic_chess960_fen_parses() {
        let fen = "rkbrnnqb/pppppppp/8/8/8/8/PPPPPPPP/RKBRNNQB w KQkq - 0 1";
        let board = BoardState::new(Some(fen)).unwrap();
        assert_eq!(board.fen(), fen);
    }

    #[test]
    fn test_chess960_castle_uci_roundtrip() {
        let fen = "rk1r3b/pppppppp/8/8/8/8/PPPPPPPP/RK1R3B w KQkq - 0 1";
        let mut board = BoardState::new(Some(fen)).unwrap();
        assert_eq!(board.fen().split_whitespace().nth(2), Some("KQkq"));

        let uci = board.apply_san_with_uci("O-O").unwrap();
        assert_eq!(uci, "b1d1");

        let mut replay = BoardState::new(Some(fen)).unwrap();
        assert_eq!(replay.san_for_uci(&uci).unwrap(), "O-O");
        replay.apply_uci(&uci).unwrap();
        assert_eq!(replay.fen(), board.fen());
    }

    #[test]
    fn test_standard_castle_uci_unchanged() {
        let mut board = BoardState::new(None).unwrap();
        let ucis: Vec<String> = ["e4", "e5", "Nf3", "Nc6", "Bb5", "a6", "Ba4", "Nf6", "O-O"]
            .iter()
            .map(|m| board.apply_san_with_uci(m).unwrap())
            .collect();
        assert_eq!(ucis.last().unwrap(), "e1g1");
    }

    #[test]
    fn test_standard_castling_legal_destinations_are_king_squares() {
        let board = BoardState::new(Some("r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1")).unwrap();
        let moves = board.legal_moves_map();
        let king_moves = moves.get("e1").unwrap();

        assert!(king_moves.contains(&"g1".to_string()));
        assert!(king_moves.contains(&"c1".to_string()));
        assert!(!king_moves.contains(&"h1".to_string()));
        assert!(!king_moves.contains(&"a1".to_string()));
    }

    #[test]
    fn test_standard_castling_uci_is_accepted_for_both_sides() {
        let mut white = BoardState::new(Some("r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1")).unwrap();
        assert_eq!(white.try_move("e1g1").unwrap().san, "O-O");

        let mut white = BoardState::new(Some("r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1")).unwrap();
        assert_eq!(white.try_move("e1c1").unwrap().san, "O-O-O");

        let mut black = BoardState::new(Some("r3k2r/8/8/8/8/8/8/R3K2R b KQkq - 0 1")).unwrap();
        assert_eq!(black.try_move("e8g8").unwrap().san, "O-O");

        let mut black = BoardState::new(Some("r3k2r/8/8/8/8/8/8/R3K2R b KQkq - 0 1")).unwrap();
        assert_eq!(black.try_move("e8c8").unwrap().san, "O-O-O");
    }
}
