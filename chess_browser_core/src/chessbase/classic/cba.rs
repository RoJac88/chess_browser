//! CBA — annotation sidecar: per-game blobs of ply-keyed annotation entries.
//!
//! Layout (verified byte-by-byte against libcbh's `Annotation/TestBase.cba`
//! fixture): each game record carries a `cba_offset` (CBH record bytes 5..9)
//! pointing at its blob. The blob starts with a 10-byte prefix (skipped),
//! then a big-endian u32 total length measured from the blob start (blobs
//! are contiguous: `start + length` is the next game's blob). The remainder
//! is a sequence of `[3-byte big-endian ply][entry]` pairs, where the ply is
//! the 0-based position in the game counting EVERY decoded ply (variations
//! and null moves consume numbers, exactly like the CBG move counter). Each
//! entry is `[1-byte type][2-byte big-endian length = content + 6][content]`.
//! A ply of `0xFF FF FF` marks game-level (not move-attached) entries.
//!
//! Entry types: 0x02 text after move, 0x82 text before move (both: 2-byte
//! big-endian language id + Windows-1252 prose), 0x03 symbol (up to three
//! raw ChessBase bytes mapped to standard PGN NAGs by [`symbol_nag`],
//! [`evaluation_nag`], [`prefix_nag`]), 0x04 highlighted squares (color +
//! 1-based column-major square pairs), 0x05 arrows (color + from + to
//! triples). All other types (sound, picture, training, medal, …) are
//! skipped by length.

use std::path::Path;

use crate::types::Color;

/// Ply marker for game-level entries; never a real move ply.
const GAME_LEVEL_PLY: u32 = 0x00FF_FFFF;

pub struct CbaFile {
    data: memmap2::Mmap,
}

impl CbaFile {
    /// Opens the sidecar if it exists; `None` when the database ships
    /// without annotations.
    pub fn open_maybe(path: &Path) -> crate::Result<Option<Self>> {
        if !path.exists() {
            return Ok(None);
        }
        let file = std::fs::File::open(path)?;
        let mmap = unsafe { memmap2::Mmap::map(&file)? };
        Ok(Some(Self { data: mmap }))
    }

    /// Parses one game's annotation blob into `(ply, comment)` pairs.
    ///
    /// Returns an empty vector when the record has no blob (offset 0) or the
    /// blob is truncated; annotation decoding must never fail game decoding.
    /// Entries come back in file order (ascending ply) with unknown entry
    /// types dropped.
    pub fn entries_at(&self, cba_offset: u32) -> Vec<(u32, CbaComment)> {
        let mut out = Vec::new();
        let base = cba_offset as usize;
        if base == 0 || base + 14 > self.data.len() {
            return out;
        }
        let len =
            u32::from_be_bytes(self.data[base + 10..base + 14].try_into().unwrap()) as usize;
        let end = (base + len).min(self.data.len());
        let mut cur = base + 14;
        while cur + 3 <= end {
            let ply = be24(&self.data[cur..cur + 3]);
            cur += 3;
            if cur + 3 > end {
                break;
            }
            let kind = self.data[cur];
            let entry_len =
                u16::from_be_bytes(self.data[cur + 1..cur + 3].try_into().unwrap()) as usize;
            cur += 3;
            let size = entry_len.saturating_sub(6);
            if cur + size > end {
                break;
            }
            let content = &self.data[cur..cur + size];
            cur += size;
            if ply != GAME_LEVEL_PLY
                && let Some(comment) = decode_entry(kind, content)
            {
                out.push((ply, comment));
            }
        }
        out
    }
}

fn be24(bytes: &[u8]) -> u32 {
    ((bytes[0] as u32) << 16) | ((bytes[1] as u32) << 8) | (bytes[2] as u32)
}

/// One decoded annotation entry attached to a single ply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CbaComment {
    /// Prose rendered before the move at this ply (type 0x82).
    TextBefore { lang: u16, text: String },
    /// Prose rendered after the move at this ply (type 0x02).
    TextAfter { lang: u16, text: String },
    /// Move/position symbol (type 0x03): up to three raw ChessBase bytes
    /// (symbol, evaluation, prefix) mapped to standard PGN NAGs by
    /// [`symbol_nag`], [`evaluation_nag`] and [`prefix_nag`].
    Symbol {
        symbol: Option<u8>,
        evaluation: Option<u8>,
        prefix: Option<u8>,
    },
    /// Highlighted squares (type 0x04): (color letter, square name).
    Squares(Vec<(char, String)>),
    /// Arrows (type 0x05): (color letter, from, to).
    Arrows(Vec<(char, String, String)>),
}

fn decode_entry(kind: u8, content: &[u8]) -> Option<CbaComment> {
    match kind {
        0x02 | 0x82 => {
            if content.len() < 2 {
                return None;
            }
            let lang = u16::from_be_bytes(content[0..2].try_into().unwrap());
            let text = decode_text(&content[2..]);
            Some(if kind == 0x02 {
                CbaComment::TextAfter { lang, text }
            } else {
                CbaComment::TextBefore { lang, text }
            })
        }
        0x03 => Some(CbaComment::Symbol {
            symbol: content.first().copied(),
            evaluation: content.get(1).copied(),
            prefix: content.get(2).copied(),
        }),
        0x04 => {
            let squares = content
                .as_chunks::<2>()
                .0
                .iter()
                .filter_map(|pair| decode_square(pair[0], pair[1]))
                .collect();
            Some(CbaComment::Squares(squares))
        }
        0x05 => {
            let arrows = content
                .as_chunks::<3>()
                .0
                .iter()
                .filter_map(|t| {
                    decode_square(t[0], t[1]).and_then(|(color, from)| {
                        decode_square(t[0], t[2]).map(|(_, to)| (color, from, to))
                    })
                })
                .collect();
            Some(CbaComment::Arrows(arrows))
        }
        _ => None,
    }
}

/// Strips trailing NUL padding and decodes the prose as Windows-1252.
fn decode_text(bytes: &[u8]) -> String {
    let end = bytes
        .iter()
        .rposition(|&b| b != 0)
        .map_or(0, |pos| pos + 1);
    super::cp1252::decode(&bytes[..end])
}

/// ChessBase highlight colors: 2 = green, 3 = yellow, everything else red
/// (libcbh's `colorName`).
fn color_letter(raw: u8) -> char {
    match raw {
        2 => 'G',
        3 => 'Y',
        _ => 'R',
    }
}

/// Decodes a 1-based column-major square byte (a1 = 1, a2 = 2, …, b1 = 9,
/// …) into its algebraic name. Byte 0 cannot name a square.
fn decode_square(color: u8, raw: u8) -> Option<(char, String)> {
    if raw == 0 {
        return None;
    }
    let col = raw - 1;
    let shak = (col % 8) * 8 + (col / 8);
    Some((color_letter(color), crate::types::square_name(crate::types::Square(shak))))
}

/// Maps the symbol byte (first content byte of a 0x03 entry) to a standard
/// PGN NAG. `mover` is the side that made the annotated move; the
/// side-dependent values follow libcbh's `NAG(code)` macro.
pub fn symbol_nag(raw: u8, mover: Color) -> Option<u8> {
    let white = mover == Color::White;
    match raw {
        0x01 => Some(1), // good move
        0x02 => Some(2), // poor move
        0x03 => Some(3), // excellent move
        0x04 => Some(4), // blunder
        0x05 => Some(5), // interesting move
        0x06 => Some(6), // dubious move
        0x08 => Some(8), // only move
        0x16 => Some(if white { 22 } else { 23 }), // zugzwang
        _ => None,
    }
}

/// Maps the evaluation byte (second content byte of a 0x03 entry) to a
/// standard PGN NAG.
pub fn evaluation_nag(raw: u8, mover: Color) -> Option<u8> {
    let white = mover == Color::White;
    match raw {
        0x0b => Some(10), // equal
        0x0d => Some(13), // unclear
        0x0e => Some(14), // white slight
        0x0f => Some(15), // black slight
        0x10 => Some(16), // white clear
        0x11 => Some(17), // black clear
        0x12 => Some(18), // white decisive
        0x13 => Some(19), // black decisive
        0x20 => Some(if white { 32 } else { 33 }), // moderate development advantage
        0x24 => Some(if white { 36 } else { 37 }), // with initiative
        0x28 => Some(if white { 40 } else { 41 }), // with attack
        0x2c => Some(if white { 44 } else { 45 }), // compensation
        0x84 => Some(if white { 132 } else { 133 }), // counter play
        0x8a => Some(if white { 136 } else { 137 }), // time control pressure
        0x92 => Some(146), // novelty
        _ => None,
    }
}

/// Maps the prefix byte (third content byte of a 0x03 entry) to a standard
/// PGN NAG ("with idea", "better is", …).
pub fn prefix_nag(raw: u8) -> Option<u8> {
    match raw {
        0x8c => Some(140), // with idea
        0x8d => Some(141), // aimed against
        0x8e => Some(142), // better is
        0x8f => Some(143), // worse is
        0x90 => Some(144), // equivalent is
        0x91 => Some(145), // editorial comment
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Builds a 26-byte file header followed by one game blob
    /// (10-byte prefix + u32 BE length + `[ply][entry]` pairs), so the blob
    /// sits at offset 26 like a real database.
    fn blob(entries: &[(u32, u8, &[u8])]) -> Vec<u8> {
        let body_len: usize = entries.iter().map(|(_, _, c)| 6 + c.len()).sum();
        let mut out = vec![0u8; 26 + 10];
        out.extend_from_slice(&((14 + body_len) as u32).to_be_bytes());
        for (ply, kind, content) in entries {
            out.extend_from_slice(&ply.to_be_bytes()[1..4]);
            out.push(*kind);
            out.extend_from_slice(&((6 + content.len()) as u16).to_be_bytes());
            out.extend_from_slice(content);
        }
        out
    }

    fn entries(blob: &[u8], offset: u32) -> Vec<(u32, CbaComment)> {
        let mut map = memmap2::MmapMut::map_anon(blob.len()).unwrap();
        map.copy_from_slice(blob);
        let data: memmap2::Mmap = map.make_read_only().unwrap();
        CbaFile { data }.entries_at(offset)
    }

    #[test]
    fn parses_symbols_texts_and_skips_unknown_types() {
        let mut german = vec![0x00, 0x35];
        german.extend_from_slice("Danke".as_bytes());
        let raw = blob(&[
            (0, 0x03, &[0x01]),
            (0, 0x03, &[0x00, 0x12, 0x91]),
            (1, 0x02, &[0x00, 0x00, b'h', b'i']),
            (2, 0x82, &german),
            (3, 0x10, &[0xAA, 0xBB]), // unknown type (picture) — skipped
            (4, 0x04, &[2, 1, 3, 0x0F]), // squares: green a1? no — byte 1 = a1, byte 0x0F = a2? see below
        ]);
        let parsed = entries(&raw, 26);
        assert_eq!(parsed.len(), 5);
        assert_eq!(
            parsed[0],
            (0, CbaComment::Symbol { symbol: Some(0x01), evaluation: None, prefix: None })
        );
        assert_eq!(
            parsed[1],
            (0, CbaComment::Symbol { symbol: Some(0x00), evaluation: Some(0x12), prefix: Some(0x91) })
        );
        assert_eq!(parsed[2], (1, CbaComment::TextAfter { lang: 0, text: "hi".into() }));
        assert_eq!(
            parsed[3],
            (2, CbaComment::TextBefore { lang: 0x35, text: "Danke".into() })
        );
        // Square bytes are 1-based column-major: 1 = a1, 0x0F = 15 → file 1,
        // rank 7 → b7.
        assert_eq!(
            parsed[4],
            (4, CbaComment::Squares(vec![('G', "a1".into()), ('Y', "b7".into())]))
        );
    }

    #[test]
    fn game_level_and_zero_plies_are_filtered() {
        let raw = blob(&[
            (GAME_LEVEL_PLY, 0x03, &[0x01]),
            (0, 0x03, &[0x02]),
        ]);
        assert_eq!(
            entries(&raw, 26),
            vec![(0, CbaComment::Symbol { symbol: Some(0x02), evaluation: None, prefix: None })]
        );
    }

    #[test]
    fn truncated_blobs_degrade_to_partial_results() {
        let mut raw = blob(&[(0, 0x03, &[0x01]), (1, 0x03, &[0x02])]);
        raw.truncate(raw.len() - 2); // cuts into the last entry's content
        assert_eq!(
            entries(&raw, 26),
            vec![(0, CbaComment::Symbol { symbol: Some(0x01), evaluation: None, prefix: None })]
        );
        // Blob header itself truncated: nothing past the file header.
        assert!(entries(&raw[..26 + 10], 26).is_empty());
        // Offset 0 means "no blob".
        assert!(entries(&raw, 0).is_empty());
    }

    #[test]
    fn arrows_decode_to_names() {
        // Red arrow a1→h8: squares 1 and 64.
        let raw = blob(&[(0, 0x05, &[4, 1, 64])]);
        assert_eq!(
            entries(&raw, 26),
            vec![(0, CbaComment::Arrows(vec![('R', "a1".into(), "h8".into())]))]
        );
    }

    #[test]
    fn nag_mappings_match_libcbh() {
        use Color::{Black, White};
        // Symbols.
        assert_eq!(symbol_nag(0x01, White), Some(1));
        assert_eq!(symbol_nag(0x16, White), Some(22));
        assert_eq!(symbol_nag(0x16, Black), Some(23));
        assert_eq!(symbol_nag(0x00, White), None);
        // Evaluations: side-dependent bytes pick the mover's variant.
        assert_eq!(evaluation_nag(0x84, White), Some(132));
        assert_eq!(evaluation_nag(0x84, Black), Some(133));
        assert_eq!(evaluation_nag(0x8a, White), Some(136));
        assert_eq!(evaluation_nag(0x20, Black), Some(33));
        // Side-independent bytes.
        assert_eq!(evaluation_nag(0x10, Black), Some(16));
        assert_eq!(evaluation_nag(0x92, White), Some(146));
        assert_eq!(evaluation_nag(0x0a, White), None);
        // Prefixes.
        assert_eq!(prefix_nag(0x91), Some(145));
        assert_eq!(prefix_nag(0x8b), None);
    }
}
