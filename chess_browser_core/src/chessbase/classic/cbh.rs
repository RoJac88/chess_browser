//! CBH file: 46-byte file header + 46-byte per-game records.
//! Based on Yarin's public spec (talkchess 29468) and the record layout in
//! libcbh's MIT-licensed cbh_codec.cpp, verified against Mega Database 2010
//! (205311524 B = 46 + 46*4463293). All multi-byte fields are big-endian.

use std::path::Path;

use crate::{ChessBrowserError, Result};

pub const CBH_HEADER_SIZE: usize = 46;
pub const CBH_ENTRY_SIZE: usize = 46;

#[derive(Debug, Clone)]
pub struct CbhHeader {
    /// Number of game records+1 (stored at off 6). 0 when empty.
    pub games_plus_one: u32,
    pub raw: [u8; CBH_HEADER_SIZE],
}

#[derive(Debug, Clone, Copy)]
pub struct CbhEntry {
    raw: [u8; CBH_ENTRY_SIZE],
}

impl CbhEntry {
    pub fn flags(&self) -> u8 {
        self.raw[0]
    }

    /// bit 0 = game, bit 1 = guiding text, bit 7 = deleted
    pub fn is_game(&self) -> bool {
        self.flags() & 0x01 != 0
    }

    pub fn is_guiding_text(&self) -> bool {
        self.flags() & 0x02 != 0
    }

    pub fn is_deleted(&self) -> bool {
        self.flags() & 0x80 != 0
    }

    pub fn cbg_offset(&self) -> u32 {
        u32::from_be_bytes(self.raw[1..5].try_into().unwrap())
    }

    pub fn cba_offset(&self) -> u32 {
        u32::from_be_bytes(self.raw[5..9].try_into().unwrap())
    }

    pub fn white_id(&self) -> u32 {
        ((self.raw[9] as u32) << 16) | ((self.raw[10] as u32) << 8) | (self.raw[11] as u32)
    }

    pub fn black_id(&self) -> u32 {
        ((self.raw[12] as u32) << 16) | ((self.raw[13] as u32) << 8) | (self.raw[14] as u32)
    }

    pub fn tournament_id(&self) -> u32 {
        ((self.raw[15] as u32) << 16) | ((self.raw[16] as u32) << 8) | (self.raw[17] as u32)
    }

    /// Annotator id, bytes 18-20 big-endian (index into the .cbc name file;
    /// 0 = unset).
    pub fn annotator_id(&self) -> u32 {
        ((self.raw[18] as u32) << 16) | ((self.raw[19] as u32) << 8) | (self.raw[20] as u32)
    }

    /// Round (0 = unset). Per Yarin: byte 29 = round, byte 30 = subround.
    pub fn round(&self) -> Option<u8> {
        let v = self.raw[29];
        if v == 0 { None } else { Some(v) }
    }

    /// Subround (0 = unset), byte 30: the board in team events, the game in
    /// longer matches.
    pub fn subround(&self) -> Option<u8> {
        Some(self.raw[30]).filter(|&v| v != 0)
    }

    /// Game result, byte 27 per Yarin: 0 = 0-1, 1 = ½-½, 2 = 1-0,
    /// 3 = "line" (evaluation in byte 28), 4/5/6 = evaluation entries
    /// (-:+ / =:+ / +:-), 7 = unset (0-0).
    pub fn result(&self) -> Option<crate::types::GameResult> {
        match self.raw[27] {
            0 => Some(crate::types::GameResult::BlackWins),
            1 => Some(crate::types::GameResult::Draw),
            2 => Some(crate::types::GameResult::WhiteWins),
            _ => Some(crate::types::GameResult::Unknown),
        }
    }

    /// Per-game date, bytes 24-26 bit-packed as a big-endian 24-bit value
    /// (like every other record field): bits 0-4 day, 5-8 month, 9-20
    /// absolute year. Verified against Mega 2010 at 99.99% calendar
    /// plausibility (e.g. Harrwitz–Horwitz `0e 6c 00` = 1846-00-14, the
    /// year of their match; the earlier little-endian + 1800-offset
    /// interpretation was wrong). Records without a usable date (year 0 or
    /// impossible fields) return None so the tournament date is used.
    pub fn date(&self) -> Option<crate::types::GameDate> {
        let raw = ((self.raw[24] as u32) << 16) | ((self.raw[25] as u32) << 8) | (self.raw[26] as u32);
        let day = (raw & 0x1F) as u8;
        let month = ((raw >> 5) & 0x0F) as u8;
        let year = ((raw >> 9) & 0xFFF) as u16;
        if !(1400..=2010).contains(&year) || month > 12 || day > 31 {
            return None;
        }
        Some(crate::types::GameDate {
            year: Some(year),
            month: if month == 0 { None } else { Some(month) },
            day: if day == 0 { None } else { Some(day) },
        })
    }

    /// White Elo, bytes 31-32 big-endian (0 = unset). The low 12 bits hold
    /// the rating (libcbh masks with `& 0xFFF`); the high nibble is unused
    /// in real data and the mask only guards corrupt values. Verified
    /// against Mega 2010: Carlsen–Kramnik holds 2809/2772, the 2006
    /// Kramnik–Topalov match 2743/2813 — both exact FIDE-list values.
    pub fn white_elo(&self) -> Option<u16> {
        let v = (((self.raw[31] as u16) << 8) | (self.raw[32] as u16)) & 0x0FFF;
        if v == 0 { None } else { Some(v) }
    }

    /// Black Elo, bytes 33-34 big-endian (0 = unset); see white_elo.
    pub fn black_elo(&self) -> Option<u16> {
        let v = (((self.raw[33] as u16) << 8) | (self.raw[34] as u16)) & 0x0FFF;
        if v == 0 { None } else { Some(v) }
    }

    /// Main-variant length, byte 45: the number of FULL moves (white+black
    /// rounds; 255 = not stored, decode the game data instead). Reported as
    /// a ply estimate (2×) for the listings, which count half-moves like
    /// the PGN path.
    pub fn main_moves(&self) -> Option<u16> {
        let v = self.raw[45];
        if v == 255 { None } else { Some(v as u16 * 2) }
    }

    /// ECO code, bytes 35-36 big-endian: bits 7-15 hold the code's number
    /// plus one (A00 = 1 to E99 = 500, 0 = unset), bits 0-6 a ChessBase
    /// sub-code, which is ignored. Numbered as [`crate::openings::parse_eco`]
    /// does. Matches the ECO tags of the PGN exports of libcbh's test
    /// databases (43 games); Chess960 games hold values past E99, which
    /// read as unset.
    pub fn eco(&self) -> Option<u16> {
        let code = u16::from_be_bytes([self.raw[35], self.raw[36]]) >> 7;
        code.checked_sub(1).filter(|&eco| eco < crate::openings::ECO_COUNT)
    }

    /// The opening this record's ECO code gives, as an ECO-only key.
    pub fn opening(&self) -> Option<crate::openings::OpeningKey> {
        self.eco().and_then(crate::openings::OpeningKey::eco_only)
    }

    /// Moves count estimate stored in CBH? Deferred — use CBG.
    pub fn raw_bytes(&self) -> &[u8; CBH_ENTRY_SIZE] {
        &self.raw
    }
}

pub fn read_cbh(path: &Path) -> Result<(CbhHeader, Vec<CbhEntry>)> {
    let data = std::fs::read(path)?;
    if data.len() < CBH_HEADER_SIZE {
        return Err(ChessBrowserError::DatabaseCorrupt(format!(
            "CBH too short: {} bytes",
            data.len()
        )));
    }
    if data.len() % CBH_ENTRY_SIZE != 0 {
        // Header is 46, entry is 46, so total %46 ==0 . The file is exactly
        // 46*(games+1). Gating on modulo catches truncated files.
        return Err(ChessBrowserError::DatabaseCorrupt(format!(
            "CBH size not multiple of 46: {}",
            data.len()
        )));
    }
    let mut header_raw = [0u8; CBH_HEADER_SIZE];
    header_raw.copy_from_slice(&data[0..CBH_HEADER_SIZE]);
    // Classic CBH stores games count big-endian at 6 and duplicate at 40
    let games_plus_one = u32::from_be_bytes(header_raw[6..10].try_into().unwrap());
    let total_records = (data.len() - CBH_HEADER_SIZE) / CBH_ENTRY_SIZE;

    // Sanity: games_plus_one should be within 1 of total.
    // Intro text counts as record but not game, so allow off-by-one.
    if games_plus_one > 0 && (total_records as u32).abs_diff(games_plus_one) > 2 {
        // Not fatal — some tools leave stale counts; just warn via corrupt? keep permissive.
    }

    let header = CbhHeader {
        games_plus_one,
        raw: header_raw,
    };
    let mut entries = Vec::with_capacity(total_records);
    for i in 0..total_records {
        let off = CBH_HEADER_SIZE + i * CBH_ENTRY_SIZE;
        let mut raw = [0u8; CBH_ENTRY_SIZE];
        raw.copy_from_slice(&data[off..off + CBH_ENTRY_SIZE]);
        entries.push(CbhEntry { raw });
    }
    Ok((header, entries))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eco_decode() {
        // Values from libcbh's test databases, whose PGN exports tag these
        // games B51, A00, C42 and E21; the last two are a Chess960 game and
        // one without a code.
        let eco = |bytes: [u8; 2]| {
            let mut raw = [0u8; 46];
            raw[35..37].copy_from_slice(&bytes);
            CbhEntry { raw }.eco().and_then(crate::openings::eco_code)
        };
        assert_eq!(eco([0x4c, 0x00]).as_deref(), Some("B51"));
        assert_eq!(eco([0x00, 0x80]).as_deref(), Some("A00"));
        assert_eq!(eco([0x79, 0x80]).as_deref(), Some("C42"));
        assert_eq!(eco([0xd3, 0x00]).as_deref(), Some("E21"));
        assert_eq!(eco([0xfe, 0x14]), None);
        assert_eq!(eco([0x00, 0x00]), None);
        // Sub-codes (bits 0-6) are ignored.
        assert_eq!(eco([0x4c, 0x2a]).as_deref(), Some("B51"));
        let mut raw = [0u8; 46];
        raw[35..37].copy_from_slice(&[0x4c, 0x00]);
        let key = CbhEntry { raw }.opening().unwrap();
        assert_eq!((key.eco(), key.opening()), ("B51".into(), None));
    }

    #[test]
    fn flags_decode() {
        let mut raw = [0u8; 46];
        raw[0] = 0x01;
        let e = CbhEntry { raw };
        assert!(e.is_game());
        assert!(!e.is_guiding_text());
        assert!(!e.is_deleted());
        raw[0] = 0x03;
        let e2 = CbhEntry { raw };
        assert!(e2.is_game() && e2.is_guiding_text());
        raw[0] = 0x81;
        let e3 = CbhEntry { raw };
        assert!(e3.is_deleted());
    }
}
