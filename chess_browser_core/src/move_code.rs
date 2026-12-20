//! Compact move codes shared by `games.dat` records and the exact
//! position index.
//!
//! A code packs a plain UCI move as `from | to << 6 | promotion << 12`.
//! Encoding is exact: [`to_uci`] gives back the text [`from_uci`] accepted,
//! byte for byte, so a game stored as codes reads back unchanged. Text that
//! is not a plain lowercase UCI move (null moves, drops, other spellings)
//! has no code; callers store it some other way.

use shakmaty::{Role, Square, uci::UciMove};

/// The position is the game's last: no move was played from it.
pub(crate) const END: u16 = 0;
/// The move is not stored (or could not be encoded): consumers replay
/// the game to find it.
pub(crate) const UNKNOWN: u16 = 0xFFFF;

const PROMOTIONS: [u8; 6] = [0, b'n', b'b', b'r', b'q', b'k'];

/// `from | to << 6 | promotion << 12` (squares a1 = 0 … h8 = 63,
/// promotion 0 = none, then n b r q k). A real move never has
/// `from == to`, so no move encodes to [`END`]; anything that is not a
/// plain UCI move (null moves, malformed text) is [`UNKNOWN`].
pub(crate) fn from_uci(uci: &str) -> u16 {
    let bytes = uci.as_bytes();
    if bytes.len() != 4 && bytes.len() != 5 {
        return UNKNOWN;
    }
    let square = |file: u8, rank: u8| -> Option<u16> {
        ((b'a'..=b'h').contains(&file) && (b'1'..=b'8').contains(&rank))
            .then(|| u16::from(rank - b'1') * 8 + u16::from(file - b'a'))
    };
    let (Some(from), Some(to)) = (square(bytes[0], bytes[1]), square(bytes[2], bytes[3])) else {
        return UNKNOWN;
    };
    if from == to {
        return UNKNOWN;
    }
    // Only the lowercase letters round-trip to the same text.
    let promotion = match bytes.get(4) {
        None => 0,
        Some(&letter) => match PROMOTIONS.iter().position(|&p| p == letter && p != 0) {
            Some(index) => index as u16,
            None => return UNKNOWN,
        },
    };
    from | to << 6 | promotion << 12
}

/// The UCI text of a move code; `None` for [`END`], [`UNKNOWN`] and
/// values no encoder produces.
pub(crate) fn to_uci(code: u16) -> Option<String> {
    if code == END || code == UNKNOWN {
        return None;
    }
    let from = code & 63;
    let to = (code >> 6) & 63;
    let promotion = usize::from(code >> 12);
    if from == to || promotion >= PROMOTIONS.len() {
        return None;
    }
    let mut out = String::with_capacity(5);
    for square in [from, to] {
        out.push(char::from(b'a' + (square % 8) as u8));
        out.push(char::from(b'1' + (square / 8) as u8));
    }
    if promotion != 0 {
        out.push(char::from(PROMOTIONS[promotion]));
    }
    Some(out)
}

/// Whether `code` is a move [`from_uci`] can produce.
pub(crate) fn is_move(code: u16) -> bool {
    let from = code & 63;
    let to = (code >> 6) & 63;
    from != to && usize::from(code >> 12) < PROMOTIONS.len()
}

/// The parsed form of a move code, as `UciMove::from_ascii` would return
/// for its text; `None` for values that are not moves.
pub(crate) fn to_uci_move(code: u16) -> Option<UciMove> {
    if !is_move(code) {
        return None;
    }
    let promotion = match code >> 12 {
        0 => None,
        1 => Some(Role::Knight),
        2 => Some(Role::Bishop),
        3 => Some(Role::Rook),
        4 => Some(Role::Queen),
        _ => Some(Role::King),
    };
    Some(UciMove::Normal {
        from: Square::new(u32::from(code & 63)),
        to: Square::new(u32::from((code >> 6) & 63)),
        promotion,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn move_codes_roundtrip_uci_text() {
        for uci in [
            "e2e4", "e1g1", "e1h1", "a7a8q", "h2h1n", "b7c8r", "g7g8b", "e7e8k", "h8a1",
        ] {
            let code = from_uci(uci);
            assert_ne!(code, UNKNOWN, "{uci}");
            assert_ne!(code, END, "{uci}");
            assert_eq!(to_uci(code).as_deref(), Some(uci));
        }
        for bad in [
            "", "0000", "e2e2", "e2e9", "i2e4", "e7e8Q", "e7e8x", "e2e4qq", "E2E4",
        ] {
            assert_eq!(from_uci(bad), UNKNOWN, "{bad}");
        }
        assert_eq!(to_uci(END), None);
        assert_eq!(to_uci(UNKNOWN), None);
    }

    #[test]
    fn parsed_codes_match_parsed_text() {
        for uci in [
            "e2e4", "e1g1", "e1h1", "a7a8q", "h2h1n", "b7c8r", "g7g8b", "e7e8k",
        ] {
            let code = from_uci(uci);
            assert!(is_move(code));
            assert_eq!(
                to_uci_move(code),
                Some(UciMove::from_ascii(uci.as_bytes()).unwrap())
            );
        }
        for bad in [END, UNKNOWN, 0x0041, 7 << 12 | 1 << 6] {
            assert!(!is_move(bad), "{bad:#x}");
            assert_eq!(to_uci_move(bad), None);
        }
    }
}
