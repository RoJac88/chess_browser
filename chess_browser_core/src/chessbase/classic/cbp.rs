//! CBP — player index: 28-byte header + 67-byte records.

use std::path::Path;

use crate::{ChessBrowserError, Result};

pub const CBP_HEADER_SIZE: usize = 28;
pub const CBP_RECORD_SIZE: usize = 67;

fn contains_ignore_ascii_case(hay: &str, needle_lower: &str) -> bool {
    if needle_lower.is_empty() { return true; }
    let hay_bytes = hay.as_bytes();
    let needle_bytes = needle_lower.as_bytes();
    if needle_bytes.len() > hay_bytes.len() { return false; }
    hay_bytes.windows(needle_bytes.len()).any(|w| w.eq_ignore_ascii_case(needle_bytes))
}

#[derive(Debug)]
pub struct PlayerIndex {
    records: Vec<[u8; CBP_RECORD_SIZE]>,
}

impl PlayerIndex {
    pub fn open_maybe(path: &Path) -> Result<Self> {
        if !path.exists() {
            return Ok(Self { records: Vec::new() });
        }
        let data = std::fs::read(path)?;
        if data.len() < CBP_HEADER_SIZE {
            return Err(ChessBrowserError::DatabaseCorrupt(format!(
                "CBP too short: {}",
                data.len()
            )));
        }
        let count = u32::from_le_bytes(data[0..4].try_into().unwrap()) as usize;
        // Header is 28 + extra byte at [24] (libcbh parity)
        let extra = data.get(24).copied().unwrap_or(0) as usize;
        let header_size = CBP_HEADER_SIZE + extra;
        if data.len() < header_size {
            return Err(ChessBrowserError::DatabaseCorrupt(format!(
                "CBP header truncated: {}",
                data.len()
            )));
        }
        let expected = header_size + count * CBP_RECORD_SIZE;
        if data.len() < expected {
            return Err(ChessBrowserError::DatabaseCorrupt(format!(
                "CBP truncated: expected {expected}, got {}",
                data.len()
            )));
        }
        let mut records = Vec::with_capacity(count);
        for i in 0..count {
            let off = header_size + i * CBP_RECORD_SIZE;
            let mut rec = [0u8; CBP_RECORD_SIZE];
            rec.copy_from_slice(&data[off..off + CBP_RECORD_SIZE]);
            records.push(rec);
        }
        Ok(Self { records })
    }

    pub fn name(&self, id: u32) -> Option<String> {
        let rec = self.records.get(id as usize)?;
        // Last 30 + First 20 at off 9 per libcbh — zero-terminated within each field
        let last_bytes = &rec[9..9 + 30];
        let first_bytes = &rec[39..39 + 20];
        let last_end = last_bytes.iter().position(|&b| b == 0).unwrap_or(last_bytes.len());
        let first_end = first_bytes.iter().position(|&b| b == 0).unwrap_or(first_bytes.len());
        let last_str = std::str::from_utf8(&last_bytes[..last_end]).ok()?.trim();
        let first_str = std::str::from_utf8(&first_bytes[..first_end]).ok()?.trim();
        if last_str.is_empty() && first_str.is_empty() {
            return None;
        }
        if first_str.is_empty() {
            Some(last_str.to_string())
        } else if last_str.is_empty() {
            Some(first_str.to_string())
        } else {
            Some(format!("{last_str}, {first_str}"))
        }
    }

    /// Fast case-insensitive contains check without allocating combined string.
    pub fn matches(&self, id: u32, needle_lower: &str) -> bool {
        let Some(rec) = self.records.get(id as usize) else { return false };
        let last_bytes = &rec[9..39];
        let first_bytes = &rec[39..59];
        let last_end = last_bytes.iter().position(|&b| b == 0).unwrap_or(30);
        let first_end = first_bytes.iter().position(|&b| b == 0).unwrap_or(20);
        let last = std::str::from_utf8(&last_bytes[..last_end]).ok().unwrap_or("").trim();
        let first = std::str::from_utf8(&first_bytes[..first_end]).ok().unwrap_or("").trim();
        contains_ignore_ascii_case(last, needle_lower) || contains_ignore_ascii_case(first, needle_lower)
    }

    /// All player ids whose name contains `needle` (case-insensitive).
    /// Used by the ISO-grounded validation tests; keep available for
    /// diagnostics even in non-test builds.
    #[allow(dead_code)]
    pub fn ids_matching(&self, needle_lower: &str) -> Vec<u32> {
        (0..self.records.len() as u32)
            .filter(|&id| self.matches(id, needle_lower))
            .collect()
    }

    #[allow(dead_code)]
    pub fn len(&self) -> usize {
        self.records.len()
    }

    #[allow(dead_code)]
    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }
}
