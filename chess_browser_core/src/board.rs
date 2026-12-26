use std::collections::HashMap;

use shakmaty::{CastlingMode, Chess, Position as _, Role, fen::Fen, san::San, uci::UciMove};
use smallvec::SmallVec;

use crate::Result;
use crate::see;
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

    /// Plays a SAN move, as [`Self::apply_san_with_uci`] does without
    /// building its UCI text.
    pub(crate) fn apply_san(&mut self, san: &str) -> Result<()> {
        let m = san.parse::<San>()?.to_move(&self.chess)?;
        self.chess.play_unchecked(m);
        Ok(())
    }

    pub fn apply_uci(&mut self, uci: &str) -> Result<()> {
        let um: UciMove = uci.parse()?;
        let m = um.to_move(&self.chess)?;
        self.chess.play_unchecked(m);
        Ok(())
    }

    /// Plays an already parsed UCI move, as [`Self::apply_uci`] does with
    /// its text.
    pub fn apply_uci_move(&mut self, uci: &UciMove) -> Result<()> {
        let m = uci.to_move(&self.chess)?;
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
            is_checkmate: self.is_checkmate(),
            legal_moves: self.legal_moves_map(),
            san,
            opening: crate::openings::name_at(self),
        })
    }

    /// Static description of the current position without applying a move —
    /// seeds a game tree root from an arbitrary FEN.
    pub fn position_info(&self) -> PositionInfo {
        PositionInfo {
            fen: self.fen(),
            turn_color: self.turn_color(),
            is_check: self.is_check(),
            is_checkmate: self.is_checkmate(),
            legal_moves: self.legal_moves_map(),
            is_chess960_start: self.is_chess960_start(),
            opening: crate::openings::name_at(self),
        }
    }

    /// The occupied squares, one bit per square (a1 is bit 0).
    pub fn occupied(&self) -> u64 {
        self.chess.board().occupied().0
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

    /// True when the position parses in Chess960 castling mode (displaced
    /// king or rooks with castling rights). Castling UCI must then be
    /// king-captures-rook; in standard mode it is king from→to (e1g1).
    pub fn is_chess960(&self) -> bool {
        self.castling_mode == CastlingMode::Chess960
    }

    /// True when the position is one of the 960 legal Chess960 starting
    /// positions (strict start): standard pawn rows, empty middle, mirrored
    /// back ranks with a valid 960 array (bishops on opposite colors, king
    /// between the rooks), white to move with full `KQkq` rights, no en
    /// passant and `0 1` counters. Includes the standard start (No. 518);
    /// callers suppress the `Variant` tag for it since no `FEN`/`SetUp` is
    /// emitted there. Checked against the canonical [`Self::fen`] so
    /// Shredder-FEN rights spellings still match after normalization.
    pub fn is_chess960_start(&self) -> bool {
        let fen = self.fen();
        let mut parts = fen.split_whitespace();
        let (Some(placement), Some(turn), Some(castling), Some(ep), Some(half), Some(full)) = (
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
        ) else {
            return false;
        };
        if parts.next().is_some() {
            return false;
        }
        if turn != "w" || castling != "KQkq" || ep != "-" || half != "0" || full != "1" {
            return false;
        }
        let ranks: Vec<&str> = placement.split('/').collect();
        if ranks.len() != 8 {
            return false;
        }
        if ranks[1] != "pppppppp" || ranks[6] != "PPPPPPPP" {
            return false;
        }
        if ranks[2] != "8" || ranks[3] != "8" || ranks[4] != "8" || ranks[5] != "8" {
            return false;
        }
        let back_rank = ranks[7];
        if ranks[0] != back_rank.to_ascii_lowercase() {
            return false;
        }
        let back: Vec<char> = back_rank.chars().collect();
        if back.len() != 8 {
            return false;
        }
        let mut kings = 0;
        let mut queens = 0;
        let mut rooks: Vec<usize> = Vec::new();
        let mut bishops: Vec<usize> = Vec::new();
        let mut knights = 0;
        for (i, c) in back.iter().enumerate() {
            match c {
                'K' => kings += 1,
                'Q' => queens += 1,
                'R' => rooks.push(i),
                'B' => bishops.push(i),
                'N' => knights += 1,
                _ => return false,
            }
        }
        if kings != 1 || queens != 1 || rooks.len() != 2 || bishops.len() != 2 || knights != 2 {
            return false;
        }
        // Bishops on opposite square colors: on rank 1, file parity decides.
        if bishops[0] % 2 == bishops[1] % 2 {
            return false;
        }
        // King strictly between the two rooks.
        let king_file = back.iter().position(|c| *c == 'K').unwrap_or(0);
        if !(rooks[0] < king_file && king_file < rooks[1]) {
            return false;
        }
        true
    }

    /// 1-based fullmove number (see PGN: a fullmove is a white move and the
    /// following black move).
    pub fn fullmoves(&self) -> u32 {
        self.chess.fullmoves().get()
    }

    pub fn is_check(&self) -> bool {
        self.chess.is_check()
    }

    pub fn is_checkmate(&self) -> bool {
        matches!(
            self.chess.outcome(),
            shakmaty::Outcome::Known(shakmaty::KnownOutcome::Decisive { .. })
        )
    }

    pub fn legal_moves_map(&self) -> HashMap<String, Vec<String>> {
        legal_moves_map_for(&self.chess, self.castling_mode)
    }

    pub fn legal_ucis(&self) -> Vec<String> {
        self.chess
            .legal_moves()
            .into_iter()
            .map(|m| UciMove::from_move(m, self.castling_mode).to_string())
            .collect()
    }
    /// Per-root-move engine intel for Heumas suggestion ranking, keyed by the
    /// UCI `from`+`to` of the move. Promotion variants collapse into one entry
    /// with the queen played. `threat` is the material the opponent can win
    /// right now (their capture plus our legal recapture); `threat_after` is
    /// the same measure after the move — a move that dissolves a standing
    /// threat scores `threat − threat_after`, and a checking move is measured
    /// against the evasion-only reply set. `replies` is the opponent's legal
    /// move map after the move, kept for future deeper passes.
    pub fn reply_moves(&self) -> ReplyMoves {
        let mut best: HashMap<(shakmaty::Square, shakmaty::Square), shakmaty::Move> =
            HashMap::new();
        for m in self.chess.legal_moves() {
            // Keys follow the app's UCI convention (castling = king from→to),
            // matching the destination map the frontend ranks against.
            let uci = UciMove::from_move(m, self.castling_mode);
            let (Some(from), Some(to)) = (uci.from(), uci.to()) else {
                continue;
            };
            let key = (from, to);
            let prefer = match best.get(&key) {
                None => true,
                Some(existing) => prefer_move(existing, &m),
            };
            if prefer {
                best.insert(key, m);
            }
        }
        let mut moves: HashMap<String, MoveIntel> = HashMap::new();
        for ((from, to), m) in best {
            let mut next = self.chess.clone();
            next.play_unchecked(m);
            let gives_check = !next.checkers().is_empty();
            let threat_after = see::material_gain(&next, THREAT_DEPTH);
            let replies = legal_moves_map_for(&next, self.castling_mode);
            moves.insert(
                format!(
                    "{}{}",
                    crate::types::square_name(Square(from as u8)),
                    crate::types::square_name(Square(to as u8))
                ),
                MoveIntel {
                    gives_check,
                    threat_after,
                    replies,
                },
            );
        }
        ReplyMoves {
            threat: self.standing_threat(),
            moves,
        }
    }

    /// Material the opponent can win right now, ignoring that it is our move.
    fn standing_threat(&self) -> i32 {
        if let Some(flipped) = flip_turn(&self.chess) {
            return see::material_gain(&flipped, THREAT_DEPTH);
        }
        standing_threat_by_see(self.chess.board(), self.chess.turn())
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

    /// Piece standing on `square`, if any. Used by the ChessBase decoder to
    /// detect captures and identify the moving piece of explicit moves.
    pub fn piece_at(&self, square: Square) -> Option<(PieceType, Color)> {
        self.chess
            .board()
            .piece_at(shakmaty::Square::new(square.0 as u32))
            .map(|p| {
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
                (piece, color)
            })
    }

    /// Plays a null move (pass): only the side to move flips, en passant
    /// rights die. Fails when the side to move is in check (a null move is
    /// illegal there). Used by the ChessBase decoder for the 0xAA null-move
    /// code found in analysis games.
    pub fn apply_null_move(&mut self) -> Result<()> {
        if self.is_check() {
            return Err(crate::ChessBrowserError::Other(
                "null move while in check".into(),
            ));
        }
        let fen_str = Fen::from_position(&self.chess, shakmaty::EnPassantMode::Legal).to_string();
        let mut parts: Vec<String> = fen_str.split_whitespace().map(str::to_string).collect();
        parts[1] = if parts[1] == "w" { "b" } else { "w" }.to_string();
        parts[3] = "-".to_string();
        let fen: Fen = parts.join(" ").parse()?;
        self.chess = fen.into_position(self.castling_mode)?;
        Ok(())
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

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
pub struct MoveResult {
    pub fen: String,
    pub turn_color: Color,
    pub is_check: bool,
    pub is_checkmate: bool,
    pub legal_moves: HashMap<String, Vec<String>>,
    pub san: String,
    /// The opening named at the position after the move, if any (see
    /// [`crate::openings`]).
    pub opening: Option<crate::openings::OpeningName>,
}

/// Static description of a position (no move applied): canonical FEN, side
/// to move, check flag and legal-move map for the tree root of an edited
/// initial position.
#[derive(Debug, Clone, serde::Serialize, specta::Type)]
pub struct PositionInfo {
    pub fen: String,
    pub turn_color: Color,
    pub is_check: bool,
    pub is_checkmate: bool,
    pub legal_moves: HashMap<String, Vec<String>>,
    /// True when [`BoardState::is_chess960_start`] holds for this position.
    pub is_chess960_start: bool,
    /// The opening named at this position, if any (see [`crate::openings`]).
    pub opening: Option<crate::openings::OpeningName>,
}

/// Engine intel for the Heumas suggester: the standing material threat
/// against the side to move plus per-root-move analysis (see
/// [`BoardState::reply_moves`]).
#[derive(Debug, Clone, serde::Serialize, specta::Type)]
pub struct ReplyMoves {
    pub threat: i32,
    pub moves: HashMap<String, MoveIntel>,
}

/// Engine intel for one root move.
#[derive(Debug, Clone, serde::Serialize, specta::Type)]
pub struct MoveIntel {
    pub gives_check: bool,
    pub threat_after: i32,
    pub replies: HashMap<String, Vec<String>>,
}

/// Plies of captures considered by the threat analysis: the opponent's
/// capture plus our legal recapture.
const THREAT_DEPTH: u8 = 2;

fn legal_moves_map_for(
    chess: &Chess,
    castling_mode: CastlingMode,
) -> HashMap<String, Vec<String>> {
    let mut map: HashMap<String, Vec<String>> = HashMap::new();
    for m in chess.legal_moves() {
        let uci = UciMove::from_move(m, castling_mode);
        if let (Some(from_sq), Some(to_sq)) = (uci.from(), uci.to()) {
            map.entry(crate::types::square_name(Square(from_sq as u8)))
                .or_default()
                .push(crate::types::square_name(Square(to_sq as u8)));
        }
    }
    map
}

/// The same position with the other side to move, for measuring the standing
/// material threat. En passant rights die with the side switch. Fails exactly
/// when the side to move is in check (the flipped position would be illegal).
fn flip_turn(chess: &Chess) -> Option<Chess> {
    let fen_str = Fen::from_position(chess, shakmaty::EnPassantMode::Legal).to_string();
    let mut parts: Vec<String> = fen_str.split_whitespace().map(str::to_string).collect();
    parts[1] = if parts[1] == "w" {
        "b".to_string()
    } else {
        "w".to_string()
    };
    parts[3] = "-".to_string();
    let fen: Fen = parts.join(" ").parse().ok()?;
    let setup = fen.clone().into_setup();
    let mode = CastlingMode::detect(&setup);
    fen.into_position(mode).ok()
}

/// Board-only stand-in for the standing threat when the position cannot be
/// turn-flipped (side to move is in check): the best same-square exchange the
/// opponent can start against any of our pieces.
fn standing_threat_by_see(board: &shakmaty::Board, defender: shakmaty::Color) -> i32 {
    let mut best = 0;
    for square in board.by_color(defender) {
        best = best.max(see::see_loss(board, square, !defender));
    }
    best
}

/// Promotion variants share one (from, to) key; the queen variant is the one
/// played and analyzed, falling back to the non-promotion move.
fn prefer_move(existing: &shakmaty::Move, candidate: &shakmaty::Move) -> bool {
    match (existing.promotion(), candidate.promotion()) {
        (_, Some(Role::Queen)) => true,
        (Some(Role::Queen), _) => false,
        _ => false,
    }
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
    fn test_chess960_start_accepts_strict_starts() {
        // Standard start (No. 518) is a valid 960 start; callers suppress
        // the Variant tag for it, but the detector itself accepts it.
        for fen in [
            "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
            "rkbrnnqb/pppppppp/8/8/8/8/PPPPPPPP/RKBRNNQB w KQkq - 0 1",
            "bbrnknqr/pppppppp/8/8/8/8/PPPPPPPP/BBRNKNQR w KQkq - 0 1",
            "nqbrkbnr/pppppppp/8/8/8/8/PPPPPPPP/NQBRKBNR w KQkq - 0 1",
        ] {
            let board = BoardState::new(Some(fen)).unwrap();
            assert!(board.is_chess960_start(), "{fen}");
            assert!(board.position_info().is_chess960_start, "{fen}");
        }
    }

    #[test]
    fn test_chess960_start_rejects_non_starts() {
        // Partial back rank, king outside the rooks, unmirrored back
        // ranks, moved pawns, developed pieces, occupied middle, black to
        // move, missing rights, wrong counters, mid-game.
        for fen in [
            "rk1r3b/pppppppp/8/8/8/8/PPPPPPPP/RK1R3B w KQkq - 0 1",
            // King outside the rooks with full rights is rejected by the
            // FEN parser itself; with no rights it parses and is rejected
            // by the strict-start check.
            "krnbbnrq/pppppppp/8/8/8/8/PPPPPPPP/KRNBBNRQ w - - 0 1",
            // Back ranks that are individually legal but not mirrored.
            "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RKBRNNQB w KQkq - 0 1",
            "rkbrnnqb/pppppppp/8/8/8/8/PPPPPPPP/RKBRNNQB b KQkq - 0 1",
            "rkbrnnqb/pppppppp/8/8/8/8/PPPPPPPP/RKBRNNQB w Kkq - 0 1",
            "rkbrnnqb/pppppppp/8/8/8/8/PPPPPPPP/RKBRNNQB w KQkq - 0 2",
            "rkbrnnqb/pppppppp/8/8/4P3/8/PPPP1PPP/RKBRNNQB w KQkq - 0 1",
            // A knight developed to c3 (back rank no longer complete).
            "rkbrnnqb/pppppppp/8/8/8/2N5/PPPPPPPP/RKBRN1QB w KQkq - 0 1",
            "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq e3 0 1",
        ] {
            let board =
                BoardState::new(Some(fen)).unwrap_or_else(|e| panic!("{fen} failed to parse: {e:?}"));
            assert!(!board.is_chess960_start(), "{fen}");
            assert!(!board.position_info().is_chess960_start, "{fen}");
        }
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

    #[test]
    fn test_reply_moves_covers_the_initial_position() {
        let board = BoardState::new(None).unwrap();
        let reply = board.reply_moves();

        assert_eq!(reply.threat, 0);
        assert_eq!(reply.moves.len(), 20);
        let e4 = reply.moves.get("e2e4").unwrap();
        assert!(!e4.gives_check);
        assert_eq!(e4.threat_after, 0);
        let reply_count: usize = e4.replies.values().map(Vec::len).sum();
        assert_eq!(reply_count, 20);
    }

    #[test]
    fn test_reply_moves_flags_check_and_hanging_destinations() {
        let board = BoardState::new(Some("4k3/8/8/8/4p3/8/8/3QK3 w - - 0 1")).unwrap();
        let reply = board.reply_moves();

        assert_eq!(reply.threat, 0);
        assert!(reply.moves.get("d1d8").unwrap().gives_check);
        assert!(!reply.moves.get("d1d5").unwrap().gives_check);
        assert_eq!(reply.moves.get("d1d3").unwrap().threat_after, 900);
        assert_eq!(reply.moves.get("d1d8").unwrap().threat_after, 900);
        assert_eq!(reply.moves.get("d1d5").unwrap().threat_after, 0);
    }

    #[test]
    fn test_reply_moves_collapses_promotion_variants() {
        let board = BoardState::new(Some("4k3/P7/8/8/8/8/8/4K3 w - - 0 1")).unwrap();
        let reply = board.reply_moves();

        let promo_keys: Vec<&String> = reply
            .moves
            .keys()
            .filter(|k| k.starts_with("a7"))
            .collect();
        assert_eq!(promo_keys, vec!["a7a8"]);
        assert!(!reply.moves.get("a7a8").unwrap().replies.is_empty());
    }

    #[test]
    fn test_reply_moves_includes_en_passant() {
        let board = BoardState::new(Some("4k3/8/8/3pP3/8/8/8/4K3 w - d6 0 1")).unwrap();
        let reply = board.reply_moves();
        assert!(reply.moves.contains_key("e5d6"));
    }

    #[test]
    fn test_reply_moves_includes_castling_keys() {
        let board = BoardState::new(Some("r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1")).unwrap();
        let reply = board.reply_moves();
        assert!(reply.moves.contains_key("e1g1"));
        assert!(reply.moves.contains_key("e1c1"));
    }

    #[test]
    fn test_reply_moves_sicilian_threat_prefer_knight_escape() {
        // 1.e4 c5 2.Nf3 Nc6 3.d4 cxd4 4.Nxd4 Nf6 5.Nc3 e5: the d4 knight is
        // attacked by the e5 pawn and the c6 knight, and every white
        // recapture fails (Qxd4?? Nxd4), so the standing threat is a whole
        // piece. Ndb5 dissolves it; Bb5 leaves it standing.
        let board =
            BoardState::new(Some("r1bqkb1r/pppp1ppp/2n2n2/4p3/3NP3/2N5/PPP2PPP/R1BQKB1R w KQkq - 0 6"))
                .unwrap();
        let reply = board.reply_moves();

        assert_eq!(reply.threat, 320);
        let nb5 = reply.moves.get("d4b5").unwrap();
        assert_eq!(nb5.threat_after, 0);
        let bb5 = reply.moves.get("f1b5").unwrap();
        assert_eq!(bb5.threat_after, 320);
    }

    #[test]
    fn test_reply_moves_axb5_threat_prefer_knight_escape() {
        // After 7...a6 the b5 knight is attacked by the a6 pawn; axb5 wins a
        // piece for a pawn (Nc3 recaptures).
        let board =
            BoardState::new(Some("r1bqkb1r/1p1p1ppp/p1n2n2/1N2p1B1/4P3/2N5/PPP2PPP/R2QKB1R w KQkq - 0 8"))
                .unwrap();
        let reply = board.reply_moves();

        assert_eq!(reply.threat, 220);
        assert_eq!(reply.moves.get("b5a3").unwrap().threat_after, 0);
        assert_eq!(reply.moves.get("a2a3").unwrap().threat_after, 220);
    }

    #[test]
    fn test_reply_moves_check_neutralizes_the_threat() {
        // The pawn on e5 attacks the d4 rook (exd4 nets 400 after Bxd4), but
        // Rd8+ is check: the only evasion is Kf7, so the threat vanishes.
        let board = BoardState::new(Some("4k3/8/5B2/4p3/3R4/8/8/6K1 w - - 0 1")).unwrap();
        let reply = board.reply_moves();

        assert_eq!(reply.threat, 400);
        let rd8 = reply.moves.get("d4d8").unwrap();
        assert!(rd8.gives_check);
        assert_eq!(rd8.threat_after, 0);
    }
}
