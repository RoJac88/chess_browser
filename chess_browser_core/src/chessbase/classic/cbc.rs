//! CBC — annotator name index: 28-byte header + 62-byte records, same
//! layout family as CBP (count at 0, header size grown by the byte at 24,
//! zero-terminated name at offset 9). CBH record bytes 18..20 hold the
//! annotator id.

use std::path::Path;

use crate::{ChessBrowserError, Result};

pub const CBC_HEADER_SIZE: usize = 28;
pub const CBC_RECORD_SIZE: usize = 62;

#[derive(Debug)]
pub struct AnnotatorIndex {
    records: Vec<[u8; CBC_RECORD_SIZE]>,
}

impl AnnotatorIndex {
    pub fn open_maybe(path: &Path) -> Result<Self> {
        if !path.exists() {
            return Ok(Self { records: Vec::new() });
        }
        let data = std::fs::read(path)?;
        if data.len() < CBC_HEADER_SIZE {
            return Err(ChessBrowserError::DatabaseCorrupt(format!(
                "CBC too short: {}",
                data.len()
            )));
        }
        let count = u32::from_le_bytes(data[0..4].try_into().unwrap()) as usize;
        let extra = data.get(24).copied().unwrap_or(0) as usize;
        let header_size = CBC_HEADER_SIZE + extra;
        if data.len() < header_size {
            return Err(ChessBrowserError::DatabaseCorrupt(format!(
                "CBC header truncated: {}",
                data.len()
            )));
        }
        let expected = header_size + count * CBC_RECORD_SIZE;
        if data.len() < expected {
            return Err(ChessBrowserError::DatabaseCorrupt(format!(
                "CBC truncated: expected {expected}, got {}",
                data.len()
            )));
        }
        let mut records = Vec::with_capacity(count);
        for i in 0..count {
            let off = header_size + i * CBC_RECORD_SIZE;
            let mut rec = [0u8; CBC_RECORD_SIZE];
            rec.copy_from_slice(&data[off..off + CBC_RECORD_SIZE]);
            records.push(rec);
        }
        Ok(Self { records })
    }

    /// Annotator display name (Windows-1252), `None` for unknown/empty ids.
    pub fn name(&self, id: u32) -> Option<String> {
        let rec = self.records.get(id as usize)?;
        let bytes = &rec[9..9 + 45];
        let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
        let name = super::cp1252::decode(&bytes[..end]);
        let name = name.trim();
        (!name.is_empty()).then(|| name.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn name_lookup() {
        // Header is 28 bytes grown by the extra byte at [24] (4 here).
        let mut data = vec![0u8; CBC_HEADER_SIZE + 4];
        data[0..4].copy_from_slice(&2u32.to_le_bytes());
        data[24] = 4;
        let mut rec = [0u8; CBC_RECORD_SIZE];
        rec[9..9 + 12].copy_from_slice(b"Test Creator");
        data.extend_from_slice(&rec);
        data.extend_from_slice(&[0u8; CBC_RECORD_SIZE]);

        let dir = std::env::temp_dir().join("chess-browser-cbc-test");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("index.cbc");
        std::fs::write(&path, &data).unwrap();
        let index = AnnotatorIndex::open_maybe(&path).unwrap();

        assert_eq!(index.name(0).as_deref(), Some("Test Creator"));
        assert_eq!(index.name(1), None); // empty record
        assert_eq!(index.name(2), None); // past the end
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn truncated_file_is_rejected() {
        let mut data = vec![0u8; CBC_HEADER_SIZE];
        data[0..4].copy_from_slice(&1u32.to_le_bytes());
        let dir = std::env::temp_dir().join("chess-browser-cbc-test");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("truncated.cbc");
        std::fs::write(&path, &data).unwrap();
        assert!(matches!(
            AnnotatorIndex::open_maybe(&path),
            Err(ChessBrowserError::DatabaseCorrupt(_))
        ));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn missing_file_is_empty_index() {
        let index = AnnotatorIndex::open_maybe(Path::new("/nonexistent")).unwrap();
        assert_eq!(index.name(0), None);
    }
}
