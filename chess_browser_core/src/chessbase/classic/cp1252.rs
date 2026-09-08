//! Windows-1252 text decoding for ChessBase string fields (annotation
//! prose, names). Latin-1 plus the 0x80..=0x9F block ChessBase fills with
//! typographic characters; bytes that have no cp1252 mapping (0x81, 0x8D,
//! 0x8F, 0x90, 0x9D) decode to their C1 control code point, matching the
//! WHATWG windows-1252 decoder.

/// The 0x80..=0x9F block; index 0 = byte 0x80. `None` = no cp1252 mapping.
const HIGH: [Option<char>; 32] = [
    Some('\u{20AC}'), // 0x80 EURO SIGN
    None,             // 0x81
    Some('\u{201A}'), // 0x82 SINGLE LOW-9 QUOTATION MARK
    Some('\u{0192}'), // 0x83 LATIN SMALL LETTER F WITH HOOK
    Some('\u{201E}'), // 0x84 DOUBLE LOW-9 QUOTATION MARK
    Some('\u{2026}'), // 0x85 HORIZONTAL ELLIPSIS
    Some('\u{2020}'), // 0x86 DAGGER
    Some('\u{2021}'), // 0x87 DOUBLE DAGGER
    Some('\u{02C6}'), // 0x88 MODIFIER LETTER CIRCUMFLEX ACCENT
    Some('\u{2030}'), // 0x89 PER MILLE SIGN
    Some('\u{0160}'), // 0x8A LATIN CAPITAL LETTER S WITH CARON
    Some('\u{2039}'), // 0x8B SINGLE LEFT-POINTING ANGLE QUOTATION MARK
    Some('\u{0152}'), // 0x8C LATIN CAPITAL LIGATURE OE
    None,             // 0x8D
    Some('\u{017D}'), // 0x8E LATIN CAPITAL LETTER Z WITH CARON
    None,             // 0x8F
    None,             // 0x90
    Some('\u{2018}'), // 0x91 LEFT SINGLE QUOTATION MARK
    Some('\u{2019}'), // 0x92 RIGHT SINGLE QUOTATION MARK
    Some('\u{201C}'), // 0x93 LEFT DOUBLE QUOTATION MARK
    Some('\u{201D}'), // 0x94 RIGHT DOUBLE QUOTATION MARK
    Some('\u{2022}'), // 0x95 BULLET
    Some('\u{2013}'), // 0x96 EN DASH
    Some('\u{2014}'), // 0x97 EM DASH
    Some('\u{02DC}'), // 0x98 SMALL TILDE
    Some('\u{2122}'), // 0x99 TRADE MARK SIGN
    Some('\u{0161}'), // 0x9A LATIN SMALL LETTER S WITH CARON
    Some('\u{203A}'), // 0x9B SINGLE RIGHT-POINTING ANGLE QUOTATION MARK
    Some('\u{0153}'), // 0x9C LATIN SMALL LIGATURE OE
    None,             // 0x9D
    Some('\u{017E}'), // 0x9E LATIN SMALL LETTER Z WITH CARON
    Some('\u{0178}'), // 0x9F LATIN CAPITAL LETTER Y WITH DIAERESIS
];

fn decode_byte(b: u8) -> char {
    if (0x80..=0x9F).contains(&b) {
        HIGH[(b - 0x80) as usize].unwrap_or(b as char)
    } else {
        b as char
    }
}

/// Decodes a Windows-1252 byte string into a `String`.
pub(crate) fn decode(bytes: &[u8]) -> String {
    bytes.iter().map(|&b| decode_byte(b)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ascii_is_identity() {
        assert_eq!(decode(b"Hello, world"), "Hello, world");
    }

    #[test]
    fn high_block_maps_typographic_characters() {
        assert_eq!(decode(&[0xE4]), "\u{e4}"); // Latin-1 range: ä
        assert_eq!(decode(&[0x80]), "\u{20AC}"); // €
        assert_eq!(decode(&[0x93, 0x62, 0x94]), "\u{201C}b\u{201D}");
        assert_eq!(decode(&[0xDF, 0xE9]), "ßé");
        // Unmapped bytes fall back to their C1 control code point.
        assert_eq!(decode(&[0x81]), "\u{81}");
    }
}
