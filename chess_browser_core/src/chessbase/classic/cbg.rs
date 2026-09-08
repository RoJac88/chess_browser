//! CBG — game move data: 26-byte file header + variable game blobs.
//!
//! Move decoding follows the public CBH format documentation (Yarin,
//! talkchess.com viewtopic t=29468) cross-checked against the MIT-licensed
//! table extraction in libcbh. A stream byte decodes as
//! `sem = LOOKUP[(raw - count) & 0xFF]`, where LOOKUP is the 256-byte
//! permutation table from ChessProgram18.exe and the result is a *semantic
//! index*: piece-move deltas for the currently addressable queen/rook/
//! bishop/knight slots, pawn moves by slot, king moves, castling, a null
//! move, a multibyte-move marker, variation push/pop and padding. Piece
//! identity is tracked per side as ordered slot lists that compact when
//! pieces are captured (`Vec::remove` implements the documented "second
//! piece becomes first" rule); pawn slots stay fixed by initial file.
//! This is an independent Rust implementation from the documented format —
//! no code from GPL readers (Scid / Scidb).
//!
//! Game comments and NAGs are NOT part of the CBG stream: annotated games'
//! blobs contain only moves and variation push/pop markers (verified against
//! libcbh's annotated `Annotation/TestBase` fixture, whose four blobs are
//! plain move streams). Annotations live in the .cba sidecar keyed by ply —
//! decoded by [`super::cba`]. A small set of Mega 2010 games (≈282) still
//! fails to decode for an unverified separate reason and is skipped as
//! corrupt.
//!
//! Chess960 games (blob flags `0x0a`, always with a setup blob) decode with
//! the same translation table and 28-byte setup layout as standard games —
//! verified against the eight Aronian–Svidler Mainz 2006 Chess960 World
//! Championship games in Mega Database 2010. The only 960-specific handling
//! is castling: in Chess960 mode the emitted UCI is king-captures-rook.

use std::path::Path;

use crate::types::{Color, PieceType, Square};
use crate::{BoardState, ChessBrowserError, Result};

pub const CBG_HEADER_SIZE: usize = 26;

#[derive(Debug, Clone)]
pub struct DecodedGame {
    pub initial_fen: Option<String>,
    pub moves: Vec<String>, // UCI
    /// Global ply of each mainline move, parallel to `moves`. The counter
    /// advances for EVERY decoded ply — variation and null-move plies
    /// consume numbers too — matching the .cba file's "position in game"
    /// key. Emitted mainline plies are strictly increasing but may have
    /// gaps where variations were decoded.
    pub mainline_plies: Vec<u32>,
    /// Blob flags `0x0a`: the start position is a Chess960 shuffle.
    /// Downstream (PGN export) uses this for the `Variant "Chess960"` tag;
    /// move replay stays purely FEN-driven.
    pub is_chess960: bool,
}

pub struct CbgFile {
    data: memmap2::Mmap,
}

impl CbgFile {
    pub fn open(path: &Path) -> Result<Self> {
        let file = std::fs::File::open(path)?;
        let mmap = unsafe { memmap2::Mmap::map(&file)? };
        if mmap.len() < CBG_HEADER_SIZE {
            return Err(ChessBrowserError::DatabaseCorrupt(format!(
                "CBG too short: {} bytes",
                mmap.len()
            )));
        }
        Ok(Self { data: mmap })
    }

    pub fn decode_at(&self, off: u32) -> Result<DecodedGame> {
        let off = off as usize;
        if off + 4 > self.data.len() {
            return Err(ChessBrowserError::DatabaseCorrupt(format!(
                "CBG offset out of range: {off}"
            )));
        }
        let raw = u32::from_be_bytes(self.data[off..off + 4].try_into().unwrap());
        let flags = (raw >> 24) as u8;
        let size = (raw & 0x00FF_FFFF) as usize;
        let has_setup = flags & 0x40 != 0;
        let is_raw = flags & 0x80 != 0;

        if size < 4 || off + size > self.data.len() {
            return Err(ChessBrowserError::DatabaseCorrupt(format!(
                "CBG game size invalid at {off}: size {size}"
            )));
        }

        // Some records cannot be decoded with the regular scheme (their
        // start byte carries marker bits).
        if flags & 0x05 != 0 {
            return Err(ChessBrowserError::DatabaseCorrupt(format!(
                "CBG: game at {off} is marked undecodable"
            )));
        }
        // Chess960 games (flags 0x0a, always with a setup blob) use their
        // own lookup table with the move count subtracted after the lookup
        // (see MOVE_NUMBER_LOOKUP_960) and a 36-byte setup blob; the move
        // semantics are shared. In Chess960 mode castling UCI is
        // king-captures-rook (handled in the Oo/Ooo and Multi arms).
        let is_chess960 = flags & 0x0a != 0;

        if is_raw {
            // Unencoded data only appears for guiding texts, never games.
            return Ok(DecodedGame {
                initial_fen: None,
                moves: Vec::new(),
                mainline_plies: Vec::new(),
                is_chess960: false,
            });
        }

        let end = off + size;
        let mut cursor = off + 4;
        let mut initial_fen = None;

        let board = if has_setup {
            // Chess960 setup blobs are 36 bytes (28-byte-equivalent header
            // and bitstream plus 8 trailing bytes); standard ones are 28.
            let setup_len = if is_chess960 { 36 } else { 28 };
            if cursor + setup_len > end {
                return Err(ChessBrowserError::DatabaseCorrupt("CBG setup truncated".into()));
            }
            let (board, fen) = if is_chess960 {
                parse_960_setup(&self.data[cursor..cursor + setup_len])?
            } else {
                parse_setup(&self.data[cursor..cursor + setup_len])?
            };
            cursor += setup_len;
            initial_fen = Some(fen);
            board
        } else {
            BoardState::new(None)?
        };

        let mut decoder = Decoder::new_with_mode(board, is_chess960);
        let (moves, mainline_plies) = decoder.run(&self.data[cursor..end])?;

        Ok(DecodedGame {
            initial_fen,
            moves,
            mainline_plies,
            is_chess960,
        })
    }
}

// ---------------------------------------------------------------------------
// Translation table and semantic codes
// ---------------------------------------------------------------------------

/// The 256-byte permutation extracted from ChessProgram18.exe (libcbh,
/// MIT-licensed header; the table itself is ChessBase format data, matching
/// Yarin's published tables). `sem = LOOKUP[(raw - count) & 0xFF]` yields a
/// semantic index resolved by [`sem_table`].
pub(super) const MOVE_NUMBER_LOOKUP: [u8; 256] = [
    0xa2, 0x95, 0x43, 0xf5, 0xc1, 0x3d, 0x4a, 0x6c, //   0 -   7
    0x53, 0x83, 0xcc, 0x7c, 0xff, 0xae, 0x68, 0xad, //   8 -  15
    0xd1, 0x92, 0x8b, 0x8d, 0x35, 0x81, 0x5e, 0x74, //  16 -  23
    0x26, 0x8e, 0xab, 0xca, 0xfd, 0x9a, 0xf3, 0xa0, //  24 -  31
    0xa5, 0x15, 0xfc, 0xb1, 0x1e, 0xed, 0x30, 0xea, //  32 -  39
    0x22, 0xeb, 0xa7, 0xcd, 0x4e, 0x6f, 0x2e, 0x24, //  40 -  47
    0x32, 0x94, 0x41, 0x8c, 0x6e, 0x58, 0x82, 0x50, //  48 -  55
    0xbb, 0x02, 0x8a, 0xd8, 0xfa, 0x60, 0xde, 0x52, //  56 -  63
    0xba, 0x46, 0xac, 0x29, 0x9d, 0xd7, 0xdf, 0x08, //  64 -  71
    0x21, 0x01, 0x66, 0xa3, 0xf1, 0x19, 0x27, 0xb5, //  72 -  79
    0x91, 0xd5, 0x42, 0x0e, 0xb4, 0x4c, 0xd9, 0x18, //  80 -  87
    0x5f, 0xbc, 0x25, 0xa6, 0x96, 0x04, 0x56, 0x6a, //  88 -  95
    0xaa, 0x33, 0x1c, 0x2b, 0x73, 0xf0, 0xdd, 0xa4, //  96 - 103
    0x37, 0xd3, 0xc5, 0x10, 0xbf, 0x5a, 0x23, 0x34, // 104 - 111
    0x75, 0x5b, 0xb8, 0x55, 0xd2, 0x6b, 0x09, 0x3a, // 112 - 119
    0x57, 0x12, 0xb3, 0x77, 0x48, 0x85, 0x9b, 0x0f, // 120 - 127
    0x9e, 0xc7, 0xc8, 0xa1, 0x7f, 0x7a, 0xc0, 0xbd, // 128 - 135
    0x31, 0x6d, 0xf6, 0x3e, 0xc3, 0x11, 0x71, 0xce, // 136 - 143
    0x7d, 0xda, 0xa8, 0x54, 0x90, 0x97, 0x1f, 0x44, // 144 - 151
    0x40, 0x16, 0xc9, 0xe3, 0x2c, 0xcb, 0x84, 0xec, // 152 - 159
    0x9f, 0x3f, 0x5c, 0xe6, 0x76, 0x0b, 0x3c, 0x20, // 160 - 167
    0xb7, 0x36, 0x00, 0xdc, 0xe7, 0xf9, 0x4f, 0xf7, // 168 - 175
    0xaf, 0x06, 0x07, 0xe0, 0x1a, 0x0a, 0xa9, 0x4b, // 176 - 183
    0x0c, 0xd6, 0x63, 0x87, 0x89, 0x1d, 0x13, 0x1b, // 184 - 191
    0xe4, 0x70, 0x05, 0x47, 0x67, 0x7b, 0x2f, 0xee, // 192 - 199
    0xe2, 0xe8, 0x98, 0x0d, 0xef, 0xcf, 0xc4, 0xf4, // 200 - 207
    0xfb, 0xb0, 0x17, 0x99, 0x64, 0xf2, 0xd4, 0x2a, // 208 - 215
    0x03, 0x4d, 0x78, 0xc6, 0xfe, 0x65, 0x86, 0x88, // 216 - 223
    0x79, 0x45, 0x3b, 0xe5, 0x49, 0x8f, 0x2d, 0xb9, // 224 - 231
    0xbe, 0x62, 0x93, 0x14, 0xe9, 0xd0, 0x38, 0x9c, // 232 - 239
    0xb2, 0xc2, 0x59, 0x5d, 0xb6, 0x72, 0x51, 0xf8, // 240 - 247
    0x28, 0x7e, 0x61, 0x39, 0xe1, 0xdb, 0x69, 0x80, // 248 - 255
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PawnKind {
    Single,
    Double,
    Right,
    Left,
}

/// One of the 256 semantic indices a translated byte can resolve to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Sem {
    /// 0x00: pass (side to move flips).
    NullMove,
    /// 0xeb: an explicit two-byte from/to move follows.
    Multi,
    /// 0xec: padding, skipped and not counted as a move.
    Dummy,
    /// 0xed-0xfd: unused indices, skipped.
    Unused,
    /// 0xfe: variation start.
    Push,
    /// 0xff: variation end; at depth 0 terminates the game data.
    Pop,
    /// King step as mod-8 delta components (7 ≡ -1).
    King(i8, i8),
    /// 0x09: O-O. 0x0a: O-O-O.
    Oo,
    Ooo,
    /// Piece move: class (0=queen, 1=rook, 2=bishop, 3=knight), slot index,
    /// delta components mod 8 (each component means +n or n-8 squares;
    /// board bounds disambiguate). Slot 0..2 are single-byte addressable;
    /// higher slots only ever move via explicit multibyte moves.
    Piece(u8, u8, i8, i8),
    /// Pawn move by slot (a..h file at the standard start) and kind.
    Pawn(u8, PawnKind),
}

fn fill_queen(t: &mut [Sem; 256], base: usize, slot: u8) {
    for i in 0..7u16 {
        t[base + i as usize] = Sem::Piece(0, slot, 0, (i + 1) as i8);
        t[base + 7 + i as usize] = Sem::Piece(0, slot, (i + 1) as i8, 0);
        t[base + 14 + i as usize] = Sem::Piece(0, slot, (i + 1) as i8, (i + 1) as i8);
        t[base + 21 + i as usize] = Sem::Piece(0, slot, (i + 1) as i8, (7 - i) as i8);
    }
}

fn fill_rook(t: &mut [Sem; 256], base: usize, slot: u8) {
    for i in 0..7u16 {
        t[base + i as usize] = Sem::Piece(1, slot, 0, (i + 1) as i8);
        t[base + 7 + i as usize] = Sem::Piece(1, slot, (i + 1) as i8, 0);
    }
}

fn fill_bishop(t: &mut [Sem; 256], base: usize, slot: u8) {
    for i in 0..7u16 {
        t[base + i as usize] = Sem::Piece(2, slot, (i + 1) as i8, (i + 1) as i8);
        t[base + 7 + i as usize] = Sem::Piece(2, slot, (i + 1) as i8, (7 - i) as i8);
    }
}

fn fill_knight(t: &mut [Sem; 256], base: usize, slot: u8) {
    // Signed knight deltas as mod-8 components:
    // (2,1) (1,2) (-1,2) (-2,1) (-2,-1) (-1,-2) (1,-2) (2,-1).
    const KNIGHT_DELTAS: [(i8, i8); 8] = [
        (2, 1),
        (1, 2),
        (7, 2),
        (6, 1),
        (6, 7),
        (7, 6),
        (1, 6),
        (2, 7),
    ];
    for (i, &(dx, dy)) in KNIGHT_DELTAS.iter().enumerate() {
        t[base + i] = Sem::Piece(3, slot, dx, dy);
    }
}

/// The 256-byte permutation for Chess960 games, from the same
/// ChessProgram18.exe tables as [`MOVE_NUMBER_LOOKUP`] (cross-checked
/// against the independently published libcbh table, whose file header is
/// MIT-licensed; the table itself is ChessBase format data like the
/// standard one above). Decoding differs in two ways: the count is
/// subtracted *after* the lookup (`sem = LOOKUP960[raw] - count`), and the
/// setup blob is 36 bytes (see [`parse_960_setup`]).
pub(super) const MOVE_NUMBER_LOOKUP_960: [u8; 256] = [
    0x38, 0x50, 0x64, 0xcc, 0x9f, 0x56, 0x6f, 0x73, //   0 -   7
    0x4d, 0x41, 0x66, 0xa2, 0xc6, 0xb9, 0x96, 0x47, //   8 -  15
    0xee, 0xcf, 0xb1, 0x6d, 0x48, 0x4f, 0x44, 0x20, //  16 -  23
    0x15, 0xbe, 0x82, 0x09, 0x34, 0x99, 0xeb, 0x1a, //  24 -  31
    0x33, 0x7c, 0xab, 0x59, 0x00, 0x22, 0x24, 0xb0, //  32 -  39
    0xb4, 0xfa, 0x85, 0xdd, 0x57, 0xf3, 0xd9, 0xd2, //  40 -  47
    0x8a, 0x8d, 0x70, 0xb5, 0x6e, 0x43, 0xa7, 0x0b, //  48 -  55
    0x27, 0x08, 0xea, 0xb3, 0x94, 0x1c, 0x63, 0x1b, //  56 -  63
    0x2b, 0xc5, 0x0c, 0xd4, 0x3f, 0x37, 0xe8, 0xde, //  64 -  71
    0xa6, 0x23, 0xef, 0x06, 0xfd, 0x3e, 0xc1, 0x40, //  72 -  79
    0x32, 0xdf, 0x2d, 0xc8, 0xd0, 0x0f, 0xf1, 0xe2, //  80 -  87
    0x7a, 0x95, 0xec, 0x3c, 0xca, 0x49, 0x11, 0xe0, //  88 -  95
    0x25, 0xd8, 0x30, 0xfe, 0x2e, 0xba, 0xdc, 0xaa, //  96 - 103
    0x53, 0x4c, 0xd1, 0x5e, 0x67, 0x8b, 0x0d, 0x9e, // 104 - 111
    0xa9, 0xbf, 0x05, 0x78, 0x35, 0xc4, 0xb6, 0xa4, // 112 - 119
    0x4b, 0xd6, 0x04, 0x52, 0xa8, 0x76, 0x2c, 0xbd, // 120 - 127
    0xae, 0x39, 0xb2, 0xe3, 0x03, 0x81, 0x17, 0x9a, // 128 - 135
    0x3d, 0x68, 0xc0, 0x65, 0x92, 0xc9, 0xf7, 0x77, // 136 - 143
    0x16, 0xff, 0xf5, 0xe1, 0x1e, 0x36, 0xbb, 0x86, // 144 - 151
    0x8e, 0xf9, 0x9d, 0xd5, 0x6b, 0xf4, 0x74, 0x80, // 152 - 159
    0x2f, 0x7b, 0x14, 0x97, 0x29, 0xe5, 0x4a, 0x02, // 160 - 167
    0x93, 0x5c, 0xcb, 0xa1, 0x58, 0x79, 0xf8, 0x5f, // 168 - 175
    0x26, 0x28, 0x8f, 0x7e, 0xa5, 0xed, 0xd3, 0x89, // 176 - 183
    0xc7, 0x88, 0x9b, 0x54, 0x87, 0x60, 0xda, 0xf0, // 184 - 191
    0x45, 0x3a, 0xc2, 0x84, 0x90, 0x21, 0xf6, 0xf2, // 192 - 199
    0x5a, 0x2a, 0x55, 0x18, 0x61, 0x01, 0xfb, 0xe6, // 200 - 207
    0x8c, 0x6a, 0x12, 0xb8, 0x62, 0x83, 0x98, 0x10, // 208 - 215
    0x71, 0x5b, 0xe4, 0xad, 0xdb, 0x42, 0x0a, 0xcd, // 216 - 223
    0x46, 0xd7, 0x72, 0x07, 0xce, 0x19, 0xb7, 0x3b, // 224 - 231
    0x31, 0x9c, 0x51, 0xc3, 0x69, 0xa3, 0x91, 0xe9, // 232 - 239
    0x0e, 0x1f, 0xfc, 0x75, 0x6c, 0x1d, 0x7d, 0xe7, // 240 - 247
    0xaf, 0x5d, 0xa0, 0xbc, 0x13, 0x7f, 0xac, 0x4e, // 248 - 255
];

/// Semantic index layout (verified against libcbh's decoder):
/// 0x00 null; 0x01-0x08 king; 0x09/0x0a castling; 0x0b-0x26 first queen;
/// 0x27-0x34 first rook; 0x35-0x42 second rook; 0x43-0x50 first bishop;
/// 0x51-0x5e second bishop; 0x5f-0x66 first knight; 0x67-0x6e second
/// knight; 0x6f-0x8e pawns (file-major, four kinds); 0x8f-0xaa second
/// queen; 0xab-0xc6 third queen; 0xc7-0xd4 third rook; 0xd5-0xe2 third
/// bishop; 0xe3-0xea third knight; 0xeb multibyte; 0xec padding;
/// 0xed-0xfd unused; 0xfe push; 0xff pop.
pub(super) fn sem_table() -> [Sem; 256] {
    let mut t = [Sem::Unused; 256];
    t[0x00] = Sem::NullMove;
    for (i, &(dx, dy)) in [
        (0i8, 1i8),
        (1, 1),
        (1, 0),
        (1, 7),
        (0, 7),
        (7, 7),
        (7, 0),
        (7, 1),
    ]
    .iter()
    .enumerate()
    {
        t[0x01 + i] = Sem::King(dx, dy);
    }
    t[0x09] = Sem::Oo;
    t[0x0a] = Sem::Ooo;

    fill_queen(&mut t, 0x0b, 0);
    fill_rook(&mut t, 0x27, 0);
    fill_rook(&mut t, 0x35, 1);
    fill_bishop(&mut t, 0x43, 0);
    fill_bishop(&mut t, 0x51, 1);
    fill_knight(&mut t, 0x5f, 0);
    fill_knight(&mut t, 0x67, 1);
    for f in 0..8u16 {
        let base = 0x6f + 4 * f;
        t[base as usize] = Sem::Pawn(f as u8, PawnKind::Single);
        t[base as usize + 1] = Sem::Pawn(f as u8, PawnKind::Double);
        t[base as usize + 2] = Sem::Pawn(f as u8, PawnKind::Right);
        t[base as usize + 3] = Sem::Pawn(f as u8, PawnKind::Left);
    }
    fill_queen(&mut t, 0x8f, 1);
    fill_queen(&mut t, 0xab, 2);
    fill_rook(&mut t, 0xc7, 2);
    fill_bishop(&mut t, 0xd5, 2);
    fill_knight(&mut t, 0xe3, 2);

    t[0xeb] = Sem::Multi;
    t[0xec] = Sem::Dummy;
    t[0xfe] = Sem::Push;
    t[0xff] = Sem::Pop;
    t
}

// ---------------------------------------------------------------------------
// Square helpers
// ---------------------------------------------------------------------------

/// Yarin's column-major square numbering (a1=0, a2=1, …, h8=63) used by the
/// setup blob scan and multibyte moves, mapped to shakmaty indexing
/// (a1=0, b1=1, …, h8=63).
fn col_to_shak(col: u8) -> u8 {
    let rank = col % 8;
    let file = col / 8;
    file + 8 * rank
}

fn delta_target(from: u8, dx: i8, dy: i8) -> Option<u8> {
    let file = (from % 8) as i8 + dx;
    let rank = (from / 8) as i8 + dy;
    if (0..8).contains(&file) && (0..8).contains(&rank) {
        Some((rank as u8) * 8 + (file as u8))
    } else {
        None
    }
}

// ---------------------------------------------------------------------------
// Piece slot tracking
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct SideSlots {
    king: u8,
    queens: Vec<u8>,
    rooks: Vec<u8>,
    bishops: Vec<u8>,
    knights: Vec<u8>,
    /// Fixed slots by initial scan order (file at the standard start); never
    /// compacted per the spec, cleared when the pawn is captured or promotes.
    pawns: [Option<u8>; 8],
}

impl SideSlots {
    /// Initial slots in Yarin's scan order (a1→a8, b1→b8, …): the pieces of
    /// each (color, class) get slots in the order encountered.
    fn init_from_board(board: &BoardState, color: Color) -> Self {
        let mut slots = Self {
            king: 0,
            queens: Vec::new(),
            rooks: Vec::new(),
            bishops: Vec::new(),
            knights: Vec::new(),
            pawns: [None; 8],
        };
        let mut pawn_i = 0usize;
        for col in 0..64u8 {
            if let Some((pt, c)) = board.piece_at(Square(col_to_shak(col))) {
                if c != color {
                    continue;
                }
                let sq = col_to_shak(col);
                match pt {
                    PieceType::King => slots.king = sq,
                    PieceType::Queen => slots.queens.push(sq),
                    PieceType::Rook => slots.rooks.push(sq),
                    PieceType::Bishop => slots.bishops.push(sq),
                    PieceType::Knight => slots.knights.push(sq),
                    PieceType::Pawn => {
                        if pawn_i < 8 {
                            slots.pawns[pawn_i] = Some(sq);
                            pawn_i += 1;
                        }
                    }
                }
            }
        }
        slots
    }

    fn class_mut(&mut self, class: u8) -> &mut Vec<u8> {
        match class {
            0 => &mut self.queens,
            1 => &mut self.rooks,
            2 => &mut self.bishops,
            _ => &mut self.knights,
        }
    }

    /// Removes the piece standing on `sq` (a capture). Piece slots compact
    /// per the spec (second becomes first, third becomes second); pawn slots
    /// are merely cleared.
    fn remove_piece(&mut self, sq: u8) -> Result<()> {
        for class in 0..4u8 {
            let vec = self.class_mut(class);
            if let Some(pos) = vec.iter().position(|&s| s == sq) {
                vec.remove(pos);
                return Ok(());
            }
        }
        if let Some(pos) = self.pawns.iter().position(|p| *p == Some(sq)) {
            self.pawns[pos] = None;
            return Ok(());
        }
        Err(ChessBrowserError::DatabaseCorrupt(format!(
            "CBG: captured piece has no slot on square {sq}"
        )))
    }

    /// Moves the piece standing on `from` to `to`, handling promotions into
    /// the class slot lists. Returns false when no slot holds `from`.
    fn move_piece(&mut self, from: u8, to: u8, promo: Option<PieceType>) -> bool {
        if self.king == from {
            self.king = to;
            return true;
        }
        for class in 0..4u8 {
            let vec = self.class_mut(class);
            if let Some(pos) = vec.iter().position(|&s| s == from) {
                vec[pos] = to;
                return true;
            }
        }
        if let Some(pos) = self.pawns.iter().position(|p| *p == Some(from)) {
            match promo {
                Some(pt) => {
                    self.pawns[pos] = None;
                    let vec = match pt {
                        PieceType::Queen => &mut self.queens,
                        PieceType::Rook => &mut self.rooks,
                        PieceType::Bishop => &mut self.bishops,
                        _ => &mut self.knights,
                    };
                    vec.push(to);
                }
                None => self.pawns[pos] = Some(to),
            }
            return true;
        }
        false
    }
}

// ---------------------------------------------------------------------------
// Setup position blob
// ---------------------------------------------------------------------------

/// Parses the 28-byte setup blob that precedes the moves of games not
/// starting from the standard initial position, returning the board and its
/// FEN. Layout per Yarin: 0 = 1, 1 = en-passant file (bits 0-3) + side to
/// move (bit 4), 2 = castling rights, 3 = next move number, 4..28 = piece
/// bitstream scanned a1→a8, b1→b8, ….
fn parse_setup(blob: &[u8]) -> Result<(BoardState, String)> {
    const CODES: [(u8, char); 12] = [
        (0x11, 'K'),
        (0x12, 'Q'),
        (0x13, 'N'),
        (0x14, 'B'),
        (0x15, 'R'),
        (0x16, 'P'),
        (0x19, 'k'),
        (0x1A, 'q'),
        (0x1B, 'n'),
        (0x1C, 'b'),
        (0x1D, 'r'),
        (0x1E, 'p'),
    ];
    let ep_file = blob[1] & 0x0F;
    let black_to_move = blob[1] & 0x10 != 0;
    let castle_bits = blob[2];
    let move_no = blob[3];

    let get_bit = |i: usize| -> u8 { (blob[4 + i / 8] >> (7 - i % 8)) & 1 };
    let mut squares = [0u8; 64]; // Yarin column-major scan order → piece code
    let mut bit = 0usize;
    for squares_cell in &mut squares {
        if get_bit(bit) == 0 {
            bit += 1;
        } else {
            let mut code = 0u8;
            for k in 0..5 {
                code = (code << 1) | get_bit(bit + k);
            }
            bit += 5;
            *squares_cell = code;
        }
    }

    let mut placement = String::with_capacity(80);
    for rank in (0..8usize).rev() {
        let mut empty = 0usize;
        for file in 0..8usize {
            let code = squares[file * 8 + rank];
            let ch = CODES
                .iter()
                .find(|(c, _)| *c == code)
                .map(|(_, ch)| *ch);
            match ch {
                Some(ch) => {
                    if empty > 0 {
                        placement.push_str(&empty.to_string());
                        empty = 0;
                    }
                    placement.push(ch);
                }
                None => empty += 1,
            }
        }
        if empty > 0 {
            placement.push_str(&empty.to_string());
        }
        if rank > 0 {
            placement.push('/');
        }
    }

    let mut castling = String::new();
    if castle_bits & 0x02 != 0 {
        castling.push('K');
    }
    if castle_bits & 0x01 != 0 {
        castling.push('Q');
    }
    if castle_bits & 0x08 != 0 {
        castling.push('k');
    }
    if castle_bits & 0x04 != 0 {
        castling.push('q');
    }
    if castling.is_empty() {
        castling.push('-');
    }

    let ep = if ep_file == 0 {
        "-".to_string()
    } else {
        let rank_idx = if black_to_move { 2 } else { 5 };
        let shak = (rank_idx * 8) + (ep_file as usize - 1);
        crate::types::square_name(Square(shak as u8))
    };

    let fen = format!(
        "{placement} {} {castling} {ep} 0 {}",
        if black_to_move { "b" } else { "w" },
        move_no.max(1)
    );
    let board = BoardState::new(Some(&fen))?;
    Ok((board, fen))
}

/// Parses the 36-byte Chess960 setup blob: a 4-byte header with the same
/// field values as [`parse_setup`] (side to move, en-passant file, KQkq
/// castling wings, move number) in bit-packed order, a Huffman piece
/// bitstream with 1 occupancy bit + **4-bit** piece codes per square
/// (nibble 1-6 = white KQRNBP, 9-14 = black KQRNBP), padded to byte 28,
/// then 8 trailing bytes (king squares, the four castling-rook squares,
/// 2-byte start-position code) that carry no additional game state.
///
/// Verified against the eight Aronian–Svidler Mainz 2006 games: the
/// bitstream yields exactly their published start positions.
fn parse_960_setup(blob: &[u8]) -> Result<(BoardState, String)> {
    const CODES: [(u8, char); 12] = [
        (1, 'K'),
        (2, 'Q'),
        (3, 'N'),
        (4, 'B'),
        (5, 'R'),
        (6, 'P'),
        (9, 'k'),
        (10, 'q'),
        (11, 'n'),
        (12, 'b'),
        (13, 'r'),
        (14, 'p'),
    ];
    let get_bit = |i: usize| -> u8 { (blob[i / 8] >> (7 - i % 8)) & 1 };
    // Header bits: 11 reserved, side to move, 4-bit en-passant file,
    // 4 reserved, castling wings (black-short, black-long, white-short,
    // white-long), 8-bit move number.
    let black_to_move = get_bit(11) != 0;
    let ep_file = get_bit(12) << 3 | get_bit(13) << 2 | get_bit(14) << 1 | get_bit(15);
    let b_short = get_bit(20) != 0;
    let b_long = get_bit(21) != 0;
    let w_short = get_bit(22) != 0;
    let w_long = get_bit(23) != 0;
    let mut move_no = 0u8;
    for k in 0..8 {
        move_no = (move_no << 1) | get_bit(24 + k);
    }

    let mut squares = [0u8; 64]; // column-major scan order → piece code
    let mut bit = 32usize;
    for squares_cell in &mut squares {
        if bit >= 28 * 8 {
            break;
        }
        if get_bit(bit) == 0 {
            bit += 1;
        } else {
            let mut code = 0u8;
            for k in 0..4 {
                code = (code << 1) | get_bit(bit + 1 + k);
            }
            bit += 5;
            *squares_cell = code;
        }
    }

    let mut placement = String::with_capacity(80);
    for rank in (0..8usize).rev() {
        let mut empty = 0usize;
        for file in 0..8usize {
            let code = squares[file * 8 + rank];
            let ch = CODES
                .iter()
                .find(|(c, _)| *c == code)
                .map(|(_, ch)| *ch);
            match ch {
                Some(ch) => {
                    if empty > 0 {
                        placement.push_str(&empty.to_string());
                        empty = 0;
                    }
                    placement.push(ch);
                }
                None => empty += 1,
            }
        }
        if empty > 0 {
            placement.push_str(&empty.to_string());
        }
        if rank > 0 {
            placement.push('/');
        }
    }

    let mut castling = String::new();
    if w_short {
        castling.push('K');
    }
    if w_long {
        castling.push('Q');
    }
    if b_short {
        castling.push('k');
    }
    if b_long {
        castling.push('q');
    }
    if castling.is_empty() {
        castling.push('-');
    }

    let ep = if ep_file == 0 {
        "-".to_string()
    } else {
        let rank_idx = if black_to_move { 2 } else { 5 };
        let shak = (rank_idx * 8) + (ep_file as usize - 1);
        crate::types::square_name(Square(shak as u8))
    };

    let fen = format!(
        "{placement} {} {castling} {ep} 0 {}",
        if black_to_move { "b" } else { "w" },
        move_no.max(1)
    );
    let board = BoardState::new(Some(&fen))?;
    Ok((board, fen))
}

// ---------------------------------------------------------------------------
// Decoder
// ---------------------------------------------------------------------------

/// Decodes a game blob from raw bytes (fixture helper for the
/// synthetic-variation test).
#[cfg(test)]
pub(super) fn decode_blob_for_tests(data: &[u8]) -> Result<DecodedGame> {
    let mut decoder = Decoder::new_with_mode(BoardState::new(None)?, false);
    let (moves, mainline_plies) = decoder.run(data)?;
    Ok(DecodedGame {
        initial_fen: None,
        moves,
        mainline_plies,
        is_chess960: false,
    })
}

/// Fixture helper for the synthetic Chess960 blob test: decodes a full
/// 4-byte header + payload as `decode_at` would, without a file.
#[cfg(test)]
pub(super) fn decode_960_blob_for_tests(data: &[u8]) -> Result<DecodedGame> {
    let raw = u32::from_be_bytes(data[0..4].try_into().unwrap());
    let flags = (raw >> 24) as u8;
    let size = (raw & 0x00FF_FFFF) as usize;
    let is_chess960 = flags & 0x0a != 0;
    let has_setup = flags & 0x40 != 0;
    debug_assert!(is_chess960 && has_setup);
    let end = size;
    let mut cursor = 4;
    let setup_len = 36;
    let (board, fen) = parse_960_setup(&data[cursor..cursor + setup_len])?;
    cursor += setup_len;
    let mut decoder = Decoder::new_with_mode(board, is_chess960);
    let (moves, mainline_plies) = decoder.run(&data[cursor..end])?;
    Ok(DecodedGame {
        initial_fen: Some(fen),
        moves,
        mainline_plies,
        is_chess960,
    })
}

struct Decoder {
    board: BoardState,
    white: SideSlots,
    black: SideSlots,
    /// Chess960 blobs use their own lookup table with the count subtracted
    /// after (rather than before) the lookup.
    is_chess960: bool,
}

impl Decoder {
    fn new_with_mode(board: BoardState, is_chess960: bool) -> Self {
        let white = SideSlots::init_from_board(&board, Color::White);
        let black = SideSlots::init_from_board(&board, Color::Black);
        Self {
            board,
            white,
            black,
            is_chess960,
        }
    }

    /// Translates one stream byte to a semantic index. Standard blobs look
    /// the translated byte up (`LOOKUP[(raw - count)]`); Chess960 blobs
    /// subtract the move count after the lookup (`LOOKUP960[raw] - count`).
    fn translate(&self, raw: u8, count: u8) -> u8 {
        if self.is_chess960 {
            MOVE_NUMBER_LOOKUP_960[raw as usize].wrapping_sub(count)
        } else {
            MOVE_NUMBER_LOOKUP[raw.wrapping_sub(count) as usize]
        }
    }

    fn slots(&self, color: Color) -> &SideSlots {
        if color == Color::White {
            &self.white
        } else {
            &self.black
        }
    }

    fn slots_mut(&mut self, color: Color) -> &mut SideSlots {
        if color == Color::White {
            &mut self.white
        } else {
            &mut self.black
        }
    }

    fn corrupt(&self, what: &str) -> ChessBrowserError {
        ChessBrowserError::DatabaseCorrupt(format!(
            "CBG: {what} at {}",
            self.board.fen()
        ))
    }

    /// Resolves mod-8 delta components and applies the move. Each nonzero
    /// component means +n or n-8 squares; board bounds admit at most one
    /// candidate per component pair (the two interpretations of a component
    /// require disjoint rank/file windows), and shakmaty legality rejects
    /// any remaining wrong-pattern candidate (e.g. a non-knight jump for
    /// knight components).
    fn apply_piece_move(
        &mut self,
        from: u8,
        comps: (i8, i8),
        promo_bits: Option<u8>,
        emit: bool,
    ) -> Result<String> {
        let xs: [i8; 2] = if comps.0 == 0 { [0, 0] } else { [comps.0, comps.0 - 8] };
        let ys: [i8; 2] = if comps.1 == 0 { [0, 0] } else { [comps.1, comps.1 - 8] };
        let mut last_err = None;
        for &dx in &xs {
            for &dy in &ys {
                let Some(to) = delta_target(from, dx, dy) else {
                    continue;
                };
                match self.apply_explicit(from, to, promo_bits, emit) {
                    Ok(uci) => return Ok(uci),
                    Err(e) => last_err = Some(e),
                }
            }
        }
        Err(last_err.unwrap_or_else(|| self.corrupt("delta reaches no in-board square")))
    }

    /// The castling rook for `kingside` on the king's rank: the outermost
    /// same-color rook on the h-side (kingside) or a-side (queenside).
    /// Needed for Chess960 UCI (king-captures-rook); standard chess uses
    /// fixed king destinations instead.
    fn castle_rook(&self, king: u8, color: Color, kingside: bool) -> Option<u8> {
        let rank = king / 8;
        let mut rooks: Vec<u8> = (0..8)
            .map(|file| rank * 8 + file)
            .filter(|&sq| {
                self.board.piece_at(Square(sq)) == Some((PieceType::Rook, color))
            })
            .collect();
        if rooks.is_empty() {
            return None;
        }
        rooks.sort_unstable();
        Some(if kingside {
            *rooks.last().unwrap()
        } else {
            rooks[0]
        })
    }

    /// Applies an explicit move (from, to, optional promotion bits) to the
    /// board and the slot bookkeeping. Returns the UCI. `promo_bits` comes
    /// from the multibyte encoding (0=Q 1=R 2=B 3=N) and is only meaningful
    /// for pawns reaching the last rank.
    fn apply_explicit(
        &mut self,
        from: u8,
        to: u8,
        promo_bits: Option<u8>,
        emit: bool,
    ) -> Result<String> {
        let mover = self
            .board
            .piece_at(Square(from))
            .ok_or_else(|| self.corrupt("explicit move from an empty square"))?;
        let turn = self.board.turn_color();
        let (ptype, pcolor) = mover;
        if pcolor != turn {
            return Err(self.corrupt("explicit move by the side not to move"));
        }

        let captured = self
            .board
            .piece_at(Square(to))
            .filter(|(_, c)| *c != pcolor);
        let is_ep = ptype == PieceType::Pawn && captured.is_none() && from % 8 != to % 8;

        // Castling also moves the rook slot. Detect it here, before the
        // board is updated. Chess960 UCI casts king-captures-own-rook
        // (checked first — a 960 castle is itself a ±2-file king move, so
        // the standard shortcut must not fire); standard UCI casts king
        // ±2 files to the empty g/c file. The rook always lands on the
        // d/f-file; its origin is the corner square for standard UCI or
        // the captured square for Chess960 UCI.
        let castle_rook_from = if ptype == PieceType::King {
            if self.board.piece_at(Square(to)) == Some((PieceType::Rook, pcolor)) {
                Some(to)
            } else if !self.is_chess960 {
                let file_delta = (from % 8) as i8 - (to % 8) as i8;
                if file_delta.abs() == 2 {
                    Some(if to % 8 == 6 { from / 8 * 8 + 7 } else { from / 8 * 8 })
                } else {
                    None
                }
            } else {
                None
            }
        } else {
            None
        };

        let promo = if ptype == PieceType::Pawn && to / 8 == 7 && pcolor == Color::White
            || ptype == PieceType::Pawn && to / 8 == 0 && pcolor == Color::Black
        {
            let bits = promo_bits.ok_or_else(|| {
                self.corrupt("pawn promotion without an explicit promotion piece")
            })?;
            Some(match bits {
                0 => PieceType::Queen,
                1 => PieceType::Rook,
                2 => PieceType::Bishop,
                _ => PieceType::Knight,
            })
        } else {
            None
        };

        let mut uci = format!(
            "{}{}",
            crate::types::square_name(Square(from)),
            crate::types::square_name(Square(to))
        );
        if let Some(pt) = promo {
            uci.push(match pt {
                PieceType::Queen => 'q',
                PieceType::Rook => 'r',
                PieceType::Bishop => 'b',
                _ => 'n',
            });
        }
        if self.board.apply_uci(&uci).is_err() {
            return Err(self.corrupt(&format!("illegal move {uci}")));
        }

        if let Some(rook_from) = castle_rook_from {
            let kingside = (to % 8) as i8 > (from % 8) as i8;
            let rank = to / 8;
            let rook_to = if kingside { rank * 8 + 5 } else { rank * 8 + 3 };
            if !self
                .slots_mut(pcolor)
                .move_piece(rook_from, rook_to, None)
            {
                return Err(self.corrupt("castling rook has no slot"));
            }
        }

        // In Chess960 UCI the king's `to` square is the rook's origin; the
        // king itself always ends on the g/c file. Slot bookkeeping must
        // track the king's final square, not the UCI destination.
        let king_to = if castle_rook_from.is_some() {
            let kingside = (to % 8) as i8 > (from % 8) as i8;
            let rank = from / 8;
            Some(if kingside { rank * 8 + 6 } else { rank * 8 + 2 })
        } else {
            None
        };
        self.slots_mut(pcolor).move_piece(from, king_to.unwrap_or(to), promo);

        if let Some((_, cap_color)) = captured {
            self.slots_mut(cap_color).remove_piece(to)?;
        } else if is_ep {
            let dir: i8 = if pcolor == Color::White { -1 } else { 1 };
            let pawn_sq = (to as i8 + dir * 8) as u8;
            let opponent = if pcolor == Color::White {
                Color::Black
            } else {
                Color::White
            };
            self.slots_mut(opponent).remove_piece(pawn_sq)?;
        }

        if emit {
            Ok(uci)
        } else {
            Ok(String::new())
        }
    }

    /// Runs the byte stream, returning the mainline UCI moves plus the
    /// global ply of each emitted move. Variation moves count toward the
    /// global move counter (per the spec) but are not emitted; their effect
    /// on the board and slots is undone on pop. The ply counter advances for
    /// every decoded move semantic — variation and null-move plies included —
    /// mirroring libcbh's move numbering, which is what .cba files key on.
    fn run(&mut self, data: &[u8]) -> Result<(Vec<String>, Vec<u32>)> {
        let sem = sem_table();
        let mut stack: Vec<(BoardState, SideSlots, SideSlots)> = Vec::new();
        let mut count: u8 = 0;
        let mut ply: u32 = 0;
        let mut moves: Vec<String> = Vec::new();
        let mut mainline_plies: Vec<u32> = Vec::new();
        let mut pos = 0usize;

        while pos < data.len() {
            let raw = data[pos];
            pos += 1;
            let sem_idx = self.translate(raw, count);
            match sem[sem_idx as usize] {
                Sem::Dummy | Sem::Unused => {}
                Sem::Push => {
                    stack.push((self.board.clone(), self.white.clone(), self.black.clone()));
                }
                Sem::Pop => {
                    // Depth-0 pops are segment separators in flat streams,
                    // not terminators — the blob size ends the decode.
                    if let Some((board, white, black)) = stack.pop() {
                        self.board = board;
                        self.white = white;
                        self.black = black;
                    }
                }
                Sem::NullMove => {
                    if self.board.apply_null_move().is_err() {
                        return Err(self.corrupt("illegal null move"));
                    }
                    count = count.wrapping_add(1);
                    ply += 1;
                }
                Sem::Multi => {
                    if pos + 2 > data.len() {
                        return Err(ChessBrowserError::DatabaseCorrupt(
                            "CBG: truncated multibyte move".to_string(),
                        ));
                    }
                    let b1 = data[pos];
                    let b2 = data[pos + 1];
                    pos += 2;
                    // Both payload bytes go through the same translation;
                    // the 16-bit word packs promotion (bits 12-13), the
                    // destination square (6-11) and the start square (0-5)
                    // in column-major square numbering. A Chess960 castle
                    // is encoded with from == to holding the rook's square.
                    let t1 = self.translate(b1, count);
                    let t2 = self.translate(b2, count);
                    let word = (t1 as u16) << 8 | t2 as u16;
                    let from = col_to_shak((word & 0x3F) as u8);
                    let to = col_to_shak(((word >> 6) & 0x3F) as u8);
                    let promo_bits = ((word >> 12) & 0x03) as u8;
                    let turn = self.board.turn_color();
                    let uci = if from == to && self.is_chess960 {
                        // Chess960 castling marker: from == to carries the
                        // castling destination-file square (g-file = short,
                        // c-file = long); the actual king/rook squares come
                        // from the position.
                        let kingside = to % 8 == 6;
                        let king = self.slots(turn).king;
                        let rook = self
                            .castle_rook(king, turn, kingside)
                            .ok_or_else(|| self.corrupt("no castling rook"))?;
                        self.apply_explicit(king, rook, None, stack.is_empty())?
                    } else {
                        self.apply_explicit(from, to, Some(promo_bits), stack.is_empty())?
                    };
                    if !uci.is_empty() {
                        moves.push(uci);
                        mainline_plies.push(ply);
                    }
                    count = count.wrapping_add(1);
                    ply += 1;
                }
                Sem::King(..) | Sem::Oo | Sem::Ooo | Sem::Piece(..) | Sem::Pawn(..) => {                    enum Target {
                        /// From-square plus mod-8 delta components.
                        Comps(u8, i8, i8),
                        /// Fully resolved from/to squares.
                        Direct(u8, u8),
                    }
                    let turn = self.board.turn_color();
                    let target = match sem[sem_idx as usize] {
                        Sem::King(dx, dy) => {
                            Target::Comps(self.slots(turn).king, dx, dy)
                        }
                        Sem::Oo | Sem::Ooo => {
                            let from = self.slots(turn).king;
                            let kingside = sem[sem_idx as usize] == Sem::Oo;
                            let to = if self.board.is_chess960() {
                                // Chess960 UCI is king-captures-rook.
                                self.castle_rook(from, turn, kingside).ok_or_else(|| {
                                    self.corrupt("no castling rook")
                                })?
                            } else {
                                let rank = from / 8;
                                let to_file = if kingside { 6 } else { 2 };
                                rank * 8 + to_file
                            };
                            Target::Direct(from, to)
                        }
                        Sem::Piece(class, slot, dx, dy) => {
                            let from = match
                                self.slots_mut(turn).class_mut(class).get(slot as usize)
                            {
                                Some(&sq) => sq,
                                None => return Err(self.corrupt("piece slot not addressable")),
                            };
                            Target::Comps(from, dx, dy)
                        }
                        Sem::Pawn(slot, kind) => {
                            let slots = self.slots(turn);
                            let from = slots.pawns[slot as usize].ok_or_else(|| {
                                self.corrupt("move of a missing pawn")
                            })?;
                            let dir: i8 = if turn == Color::White { 1 } else { -1 };
                            // "Capture right" is the mover's right hand: toward
                            // the h-file for white, toward the a-file for black.
                            let right: i8 = if turn == Color::White { 1 } else { -1 };
                            let (dx, dy) = match kind {
                                PawnKind::Single => (0, dir),
                                PawnKind::Double => (0, 2 * dir),
                                PawnKind::Right => (right, dir),
                                PawnKind::Left => (-right, dir),
                            };
                            let to = delta_target(from, dx, dy)
                                .ok_or_else(|| self.corrupt("pawn delta off the board"))?;
                            let last_rank = if turn == Color::White { 7 } else { 0 };
                            if to / 8 == last_rank {
                                // Promotions are always explicit multibyte moves.
                                return Err(self.corrupt("single-byte pawn promotion"));
                            }
                            Target::Direct(from, to)
                        }
                        _ => unreachable!("matched arm guarantees a move semantic"),
                    };
                    let uci = match target {
                        Target::Direct(from, to) => {
                            self.apply_explicit(from, to, None, stack.is_empty())?
                        }
                        Target::Comps(from, dx, dy) => {
                            self.apply_piece_move(from, (dx, dy), None, stack.is_empty())?
                        }
                    };
                    if !uci.is_empty() {
                        moves.push(uci);
                        mainline_plies.push(ply);
                    }
                    count = count.wrapping_add(1);
                    ply += 1;
                }
            }
            if moves.len() > 2048 {
                break;
            }
        }

        Ok((moves, mainline_plies))
    }
}
