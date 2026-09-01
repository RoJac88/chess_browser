//! Static exchange evaluation for single squares.
//!
//! Used by the Heumas suggester to score how much material the opponent can
//! win by initiating a capture sequence against a square (typically the
//! destination of a candidate move). Only piece placement participates: the
//! sequence is simulated on a cloned [`Board`] with cheapest-attacker-first
//! ordering, and x-rays appear naturally because attacks are recomputed
//! against the reduced occupancy. Both sides are assumed to play only
//! beneficial captures (either side may stand pat), so a capture the opponent
//! cannot profitably start evaluates to zero loss.

use shakmaty::{Bitboard, Board, Chess, Color, Piece, Position as _, Role, Square};

const PAWN_VALUE: i32 = 100;
const KNIGHT_VALUE: i32 = 320;
const BISHOP_VALUE: i32 = 330;
const ROOK_VALUE: i32 = 500;
const QUEEN_VALUE: i32 = 900;
const KING_VALUE: i32 = 20_000;

fn role_value(role: Role) -> i32 {
    match role {
        Role::Pawn => PAWN_VALUE,
        Role::Knight => KNIGHT_VALUE,
        Role::Bishop => BISHOP_VALUE,
        Role::Rook => ROOK_VALUE,
        Role::Queen => QUEEN_VALUE,
        Role::King => KING_VALUE,
    }
}

fn piece_value(piece: Piece) -> i32 {
    role_value(piece.role)
}

/// Best-case material balance (in centipawns) for the capture sequence that
/// `attacker` can start on `to`, floored at zero: positive means the owner of
/// the piece on `to` loses material if the opponent captures, zero means the
/// sequence is unprofitable for `attacker` (they would stand pat).
pub fn see_loss(board: &Board, to: Square, attacker: Color) -> i32 {
    see_balance(board, to, attacker).max(0)
}

fn see_balance(board: &Board, to: Square, attacker: Color) -> i32 {
    let attackers = board.attacks_to(to, attacker, board.occupied());
    let Some(from) = cheapest_attacker(board, attackers) else {
        return 0;
    };
    let victim_value = board.piece_at(to).map(piece_value).unwrap_or(0);
    let mut next = board.clone();
    if let Some(piece) = next.remove_piece_at(from) {
        next.set_piece_at(to, piece);
    }
    let recapture = see_balance(&next, to, !attacker);
    (victim_value - recapture).max(0)
}

/// Best material swing (centipawns) the side to move can force within
/// `depth` plies of captures, assuming optimal play by both sides: zero when
/// no capture is profitable (standing pat is always available). Legality
/// aware — recaptures must be legal moves, so a pinned defender cannot save
/// the exchanged piece, and when the side to move is in check only legal
/// evasions participate. Promotion captures also count the promotion gain.
///
/// Capture moves only (quiets force no immediate material swing), unbounded
/// recursion is impossible because every ply removes a piece, and a capture
/// whose swing cannot beat the current best is skipped outright since the
/// child value is never negative. The deepest ply models the reply with the
/// board-only SEE on the exchange square, so a capture that wins a piece
/// but hangs the capturer to a same-square recapture is not overcounted.
pub fn material_gain(pos: &Chess, depth: u8) -> i32 {
    if depth == 0 {
        return 0;
    }
    let mut best = 0;
    for m in pos.legal_moves() {
        let Some(capture) = m.capture() else { continue };
        let swing =
            role_value(capture) + m.promotion().map_or(0, |role| role_value(role) - PAWN_VALUE);
        if swing <= best {
            continue;
        }
        let mut next = pos.clone();
        next.play_unchecked(m);
        let reply = if depth == 1 {
            see_loss(next.board(), m.to(), next.turn())
        } else {
            material_gain(&next, depth - 1)
        };
        let gain = swing - reply;
        if gain > best {
            best = gain;
        }
    }
    best
}

fn cheapest_attacker(board: &Board, attackers: Bitboard) -> Option<Square> {
    let mut best: Option<(i32, Square)> = None;
    for square in attackers {
        if let Some(piece) = board.piece_at(square) {
            let value = piece_value(piece);
            let replace = match best {
                None => true,
                Some((best_value, _)) => value < best_value,
            };
            if replace {
                best = Some((value, square));
            }
        }
    }
    best.map(|(_, square)| square)
}

#[cfg(test)]
mod tests {
    use super::*;
    use shakmaty::{CastlingMode, fen::Fen};

    fn board(fen: &str) -> Board {
        let fen: Fen = fen.parse().unwrap();
        fen.into_setup().board
    }

    fn sq(name: &str) -> Square {
        name.parse().unwrap()
    }

    #[test]
    fn free_pawn_capture_wins_the_pawn() {
        let board = board("4k3/8/8/3p4/4P3/8/8/4K3 w - - 0 1");
        assert_eq!(see_loss(&board, sq("d5"), Color::White), PAWN_VALUE);
    }

    #[test]
    fn defended_pawn_trades_evenly() {
        let board = board("4k3/8/2p5/3p4/4P3/8/8/4K3 w - - 0 1");
        assert_eq!(see_loss(&board, sq("d5"), Color::White), 0);
    }

    #[test]
    fn undefended_rook_hangs() {
        let board = board("4k3/8/8/8/8/8/3r4/3QK3 w - - 0 1");
        assert_eq!(see_loss(&board, sq("d2"), Color::White), ROOK_VALUE);
    }

    #[test]
    fn rook_recapture_cancels_queen_capture() {
        let board = board("3rk3/8/8/8/8/8/3r4/3Q1K2 w - - 0 1");
        assert_eq!(see_loss(&board, sq("d2"), Color::White), 0);
    }

    #[test]
    fn x_ray_rook_reaches_the_pawn() {
        let board = board("3r4/8/8/3p4/8/8/3R4/3RK3 w - - 0 1");
        assert_eq!(see_loss(&board, sq("d5"), Color::White), PAWN_VALUE);
    }

    #[test]
    fn hanging_queen_loses_her_value() {
        let board = board("4k3/8/8/8/4p3/3Q4/8/4K3 b - - 0 1");
        assert_eq!(see_loss(&board, sq("d3"), Color::Black), QUEEN_VALUE);
    }

    #[test]
    fn king_never_initiates_a_suicide_capture() {
        let board = board("4k3/8/8/8/2p5/3p4/3K4/8 w - - 0 1");
        assert_eq!(see_loss(&board, sq("d3"), Color::White), 0);
    }

    #[test]
    fn empty_target_square_is_free() {
        let board = board("4k3/8/8/8/8/8/8/4K3 w - - 0 1");
        assert_eq!(see_loss(&board, sq("d5"), Color::White), 0);
    }

    fn pos(fen: &str) -> Chess {
        let fen: Fen = fen.parse().unwrap();
        let setup = fen.clone().into_setup();
        let mode = CastlingMode::detect(&setup);
        fen.into_position(mode).unwrap()
    }

    #[test]
    fn undefended_capture_wins_the_full_victim() {
        let pos = pos("4k3/8/8/8/8/3q4/3R4/6K1 b - - 0 1");
        assert_eq!(material_gain(&pos, 2), ROOK_VALUE);
    }

    #[test]
    fn legal_recapture_cancels_a_defended_capture() {
        let pos = pos("4k3/8/8/8/5B2/3q4/3R4/6K1 b - - 0 1");
        // The SEE leaf on the exchange square sees the Bxd2 recapture at
        // every depth.
        assert_eq!(material_gain(&pos, 2), 0);
        assert_eq!(material_gain(&pos, 1), 0);
    }

    #[test]
    fn in_check_only_evasions_participate() {
        let pos = pos("4k3/8/8/8/8/8/8/4RK2 b - - 0 1");
        assert_eq!(material_gain(&pos, 2), 0);
    }
}
