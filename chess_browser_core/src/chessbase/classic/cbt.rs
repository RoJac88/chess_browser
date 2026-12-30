//! CBT — tournament index: 28-byte header + 99-byte records.

use std::path::Path;

use crate::crosstable::TournamentFormat;
use crate::{ChessBrowserError, Result, types::GameDate};

pub const CBT_HEADER_SIZE: usize = 28;
pub const CBT_RECORD_SIZE: usize = 99;

#[derive(Debug)]
pub struct TournamentIndex {
    records: Vec<[u8; CBT_RECORD_SIZE]>,
}

impl TournamentIndex {
    pub fn open_maybe(path: &Path) -> Result<Self> {
        if !path.exists() {
            return Ok(Self { records: Vec::new() });
        }
        let data = std::fs::read(path)?;
        if data.len() < CBT_HEADER_SIZE {
            return Err(ChessBrowserError::DatabaseCorrupt(format!(
                "CBT too short: {}",
                data.len()
            )));
        }
        let count = u32::from_le_bytes(data[0..4].try_into().unwrap()) as usize;
        let extra = data.get(24).copied().unwrap_or(0) as usize;
        let header_size = CBT_HEADER_SIZE + extra;
        if data.len() < header_size {
            return Err(ChessBrowserError::DatabaseCorrupt(format!(
                "CBT header truncated: {}",
                data.len()
            )));
        }
        let expected = header_size + count * CBT_RECORD_SIZE;
        if data.len() < expected {
            return Err(ChessBrowserError::DatabaseCorrupt(format!(
                "CBT truncated: expected {expected}, got {}",
                data.len()
            )));
        }
        let mut records = Vec::with_capacity(count);
        for i in 0..count {
            let off = header_size + i * CBT_RECORD_SIZE;
            let mut rec = [0u8; CBT_RECORD_SIZE];
            rec.copy_from_slice(&data[off..off + CBT_RECORD_SIZE]);
            records.push(rec);
        }
        Ok(Self { records })
    }

    pub fn name(&self, id: u32) -> Option<&str> {
        let rec = self.records.get(id as usize)?;
        let bytes = &rec[9..9 + 40];
        let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
        std::str::from_utf8(&bytes[..end]).ok().map(|s| s.trim()).filter(|s| !s.is_empty())
    }

    pub fn place(&self, id: u32) -> Option<&str> {
        let rec = self.records.get(id as usize)?;
        let bytes = &rec[49..49 + 30];
        let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
        std::str::from_utf8(&bytes[..end]).ok().map(|s| s.trim()).filter(|s| !s.is_empty())
    }

    /// The format from the record's type byte, whose low five bits hold it
    /// (the others are the time control). The next byte flags team events.
    /// See `CBH_FORMAT.md` for which values are confirmed.
    pub fn format(&self, id: u32) -> Option<TournamentFormat> {
        let rec = self.records.get(id as usize)?;
        if rec[84] & 1 != 0 {
            return Some(TournamentFormat::Team);
        }
        match rec[83] & 0x1f {
            2 => Some(TournamentFormat::Match),
            3 => Some(TournamentFormat::RoundRobin),
            4 => Some(TournamentFormat::Swiss),
            5 => Some(TournamentFormat::Team),
            6 => Some(TournamentFormat::Knockout),
            8 => Some(TournamentFormat::Scheveningen),
            _ => None,
        }
    }

    pub fn date(&self, id: u32) -> Option<GameDate> {
        let rec = self.records.get(id as usize)?;
        let raw = u32::from_le_bytes(rec[79..82].try_into().unwrap_or([0; 4])) & 0x00FF_FFFF;
        let raw24 = u32::from_le_bytes([rec[79], rec[80], rec[81], 0]);
        let day = (raw24 & 0x1F) as u8;
        let month = ((raw24 >> 5) & 0x0F) as u8;
        let year = ((raw24 >> 9) & 0x7FF) as u16;
        if year == 0 && month == 0 && day == 0 {
            return None;
        }
        let _ = raw;
        Some(GameDate {
            year: if year == 0 { None } else { Some(year) },
            month: if month == 0 { None } else { Some(month) },
            day: if day == 0 { None } else { Some(day) },
        })
    }
}
