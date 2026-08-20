use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use crate::{Result, format, types::CbdbGameId};

type SegmentId = u32;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum IndexKind {
    Exact,
    Mask,
}

const DAT_POSTING_SIZE: u64 = 6; // game_id u32 + ply u16
const EXACT_IDX_ENTRY_SIZE: usize = 16; // hash u64 + offset u32 + count u32
const MASK_IDX_ENTRY_SIZE: usize = 10; // key u16 + offset u32 + count u32

pub(crate) struct ExactPosting {
    pub hash: u64,
    pub game_id: CbdbGameId,
    pub ply: u32,
}

pub(crate) struct MaskPosting {
    pub key: u16,
    pub game_id: CbdbGameId,
    pub ply: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct PositionPosting {
    pub game_id: CbdbGameId,
    pub ply: u32,
}

pub struct PositionIndex {
    dir: PathBuf,
    segments: Vec<SegmentId>,
    kind: IndexKind,
}

impl PositionIndex {
    pub fn open(db_path: &Path, subdir: &str, kind: IndexKind) -> Result<Self> {
        let dir = db_path.join(subdir);
        fs::create_dir_all(&dir)?;

        let segments = Self::read_manifest(&dir)?;
        Self::cleanup_orphaned_segments(&dir, &segments)?;

        Ok(Self {
            dir,
            segments,
            kind,
        })
    }

    pub fn open_existing(db_path: &Path, subdir: &str, kind: IndexKind) -> Result<Self> {
        let dir = db_path.join(subdir);
        if !dir.is_dir() {
            return Err(crate::ChessBrowserError::InvalidFormat(format!(
                "Database is missing required index directory: {}",
                dir.display()
            )));
        }
        let segments = Self::read_manifest(&dir)?;
        Ok(Self {
            dir,
            segments,
            kind,
        })
    }

    fn manifest_path(dir: &Path) -> PathBuf {
        dir.join("manifest")
    }

    fn read_manifest(dir: &Path) -> Result<Vec<SegmentId>> {
        let manifest_path = Self::manifest_path(dir);
        if !manifest_path.exists() {
            return Ok(Vec::new());
        }

        let content = fs::read_to_string(&manifest_path)?;
        let mut segments = Vec::new();

        for line in content.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            if let Some(id) = Self::parse_segment_name(trimmed) {
                segments.push(id);
            }
        }

        Ok(segments)
    }

    fn write_manifest(&self, segments: &[SegmentId]) -> Result<()> {
        let manifest_path = Self::manifest_path(&self.dir);
        let tmp_path = self.dir.join("manifest.tmp");

        let mut content = String::new();
        content.push_str("# segment manifest\n");
        for &id in segments {
            content.push_str(&format!("seg_{id:05}\n"));
        }

        fs::write(&tmp_path, &content)?;
        fs::rename(&tmp_path, &manifest_path)?;

        Ok(())
    }

    fn check_header(f: &mut File, file_type: &str) -> Result<()> {
        let mut buf = [0u8; format::HEADER_SIZE];
        f.read_exact(&mut buf)?;

        let magic = &buf[0..4];
        let version = u16::from_le_bytes(buf[4..6].try_into().unwrap());

        if magic != &format::MAGIC {
            return Err(crate::ChessBrowserError::InvalidFormat(format!(
                "segment {} is not a valid chess browser segment",
                file_type
            )));
        }
        if version != format::CURRENT_VERSION {
            return Err(crate::ChessBrowserError::IncompatibleVersion {
                found: version,
                supported: format::CURRENT_VERSION,
            });
        }

        Ok(())
    }

    fn write_header(f: &mut File) -> Result<()> {
        use std::io::Write;
        f.write_all(&format::MAGIC)?;
        f.write_all(&format::CURRENT_VERSION.to_le_bytes())?;
        f.write_all(&format::RESERVED.to_le_bytes())?;
        f.flush()?;
        Ok(())
    }

    fn parse_segment_name(name: &str) -> Option<SegmentId> {
        let prefix = "seg_";
        if !name.starts_with(prefix) {
            return None;
        }
        let num_str = &name[prefix.len()..];
        num_str.parse::<SegmentId>().ok()
    }

    fn segment_idx_path(&self, id: SegmentId) -> PathBuf {
        self.dir.join(format!("seg_{id:05}.idx"))
    }

    fn segment_dat_path(&self, id: SegmentId) -> PathBuf {
        self.dir.join(format!("seg_{id:05}.dat"))
    }

    fn cleanup_orphaned_segments(dir: &Path, live_segments: &[SegmentId]) -> Result<()> {
        let live_set: HashSet<_> = live_segments.iter().cloned().collect();

        if !dir.exists() {
            return Ok(());
        }

        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();

            if let Some(stem) = path.file_stem() {
                let stem_str = stem.to_string_lossy();
                if let Some(id) = Self::parse_segment_name(&stem_str) {
                    if !live_set.contains(&id) {
                        fs::remove_file(&path)?;
                    }
                }
            }
        }

        Ok(())
    }

    /// Removes every segment so the index can be rebuilt from scratch as a
    /// single fresh segment. Used when a game's mainline changes: the
    /// append-only segment design cannot remove a game's old postings in
    /// place, so the whole index is rebuilt.
    pub fn reset(&mut self) -> Result<()> {
        for &id in &self.segments {
            let _ = fs::remove_file(self.segment_idx_path(id));
            let _ = fs::remove_file(self.segment_dat_path(id));
        }
        self.segments.clear();
        self.write_manifest(&self.segments)
    }

    fn next_segment_id(&self) -> SegmentId {
        self.segments.iter().max().map(|&id| id + 1).unwrap_or(0)
    }

    fn finish_segment(&mut self, seg_id: SegmentId) -> Result<()> {
        self.segments.push(seg_id);
        self.write_manifest(&self.segments)?;
        Ok(())
    }

    /// Writes one segment: a `.dat` file produced by `build` plus an `.idx`
    /// file containing the returned index entries.
    fn write_segment(
        &mut self,
        seg_id: SegmentId,
        build: impl FnOnce(&mut BufWriter<File>) -> Result<Vec<u8>>,
    ) -> Result<()> {
        let idx_path = self.segment_idx_path(seg_id);
        let dat_path = self.segment_dat_path(seg_id);

        let mut dat_file = File::create(&dat_path)?;
        Self::write_header(&mut dat_file)?;
        let mut dat = BufWriter::new(dat_file);
        let idx_entries = build(&mut dat)?;
        dat.flush()?;

        let mut idx_file = File::create(&idx_path)?;
        Self::write_header(&mut idx_file)?;
        let mut idx = BufWriter::new(idx_file);
        idx.write_all(&idx_entries)?;
        idx.flush()?;

        self.finish_segment(seg_id)
    }

    /// Appends a segment for the exact-position index.
    /// Postings are sorted in place by position hash.
    pub fn append_exact_segment(&mut self, postings: &mut [ExactPosting]) -> Result<()> {
        postings.sort_unstable_by_key(|p| p.hash);

        let seg_id = self.next_segment_id();
        self.write_segment(seg_id, |dat| {
            let mut idx_entries: Vec<u8> = Vec::new();
            let mut offset: u64 = format::HEADER_SIZE as u64;
            let mut i = 0;
            let n = postings.len();
            let mut posting_buf = [0u8; DAT_POSTING_SIZE as usize];

            while i < n {
                let key = postings[i].hash;
                let mut count = 0u32;
                while i < n && postings[i].hash == key {
                    posting_buf[0..4].copy_from_slice(&postings[i].game_id.0.to_le_bytes());
                    posting_buf[4..6].copy_from_slice(&(postings[i].ply as u16).to_le_bytes());
                    dat.write_all(&posting_buf)?;
                    count += 1;
                    i += 1;
                }
                Self::push_idx_entry(&mut idx_entries, key, offset, count, 8);
                offset += count as u64 * DAT_POSTING_SIZE;
            }

            Ok(idx_entries)
        })
    }

    /// Appends a segment for the piece-square mask index.
    pub fn append_mask_segment(&mut self, postings: &mut [MaskPosting]) -> Result<()> {
        postings.sort_unstable_by_key(|p| (p.key, p.game_id, p.ply));

        let seg_id = self.next_segment_id();
        self.write_segment(seg_id, |dat| {
            let mut idx_entries: Vec<u8> = Vec::new();
            let mut offset: u64 = format::HEADER_SIZE as u64;
            let mut i = 0;
            let n = postings.len();
            let mut posting_buf = [0u8; DAT_POSTING_SIZE as usize];

            while i < n {
                let key = postings[i].key as u64;
                let mut count = 0u32;
                while i < n && postings[i].key as u64 == key {
                    posting_buf[0..4].copy_from_slice(&postings[i].game_id.0.to_le_bytes());
                    posting_buf[4..6].copy_from_slice(&(postings[i].ply as u16).to_le_bytes());
                    dat.write_all(&posting_buf)?;
                    count += 1;
                    i += 1;
                }
                Self::push_idx_entry(&mut idx_entries, key, offset, count, 2);
                offset += count as u64 * DAT_POSTING_SIZE;
            }

            Ok(idx_entries)
        })
    }

    fn push_idx_entry(buf: &mut Vec<u8>, key: u64, offset: u64, count: u32, key_size: usize) {
        if key_size == 8 {
            buf.extend_from_slice(&key.to_le_bytes());
        } else {
            buf.extend_from_slice(&(key as u16).to_le_bytes());
        }
        buf.extend_from_slice(&(offset as u32).to_le_bytes());
        buf.extend_from_slice(&count.to_le_bytes());
    }

    fn read_segment_postings(
        &self,
        seg_id: SegmentId,
    ) -> Result<Vec<(u64, Vec<(CbdbGameId, u32)>)>> {
        let idx_path = self.segment_idx_path(seg_id);
        let dat_path = self.segment_dat_path(seg_id);
        if !idx_path.exists() || !dat_path.exists() {
            return Ok(Vec::new());
        }

        let entry_size = match self.kind {
            IndexKind::Exact => EXACT_IDX_ENTRY_SIZE,
            IndexKind::Mask => MASK_IDX_ENTRY_SIZE,
        };

        let mut idx_file = File::open(&idx_path)?;
        Self::check_header(&mut idx_file, "compact idx")?;
        let idx_len = idx_file.metadata()?.len();
        let entry_count = (idx_len as usize - format::HEADER_SIZE) / entry_size;
        if entry_count == 0 {
            return Ok(Vec::new());
        }

        let mut idx_reader = BufReader::new(idx_file);
        let mut idx_buf = [0u8; EXACT_IDX_ENTRY_SIZE];
        let header_offset = format::HEADER_SIZE as u64;

        let mut dat_file = File::open(&dat_path)?;
        Self::check_header(&mut dat_file, "compact dat")?;
        let mut dat_reader = BufReader::new(dat_file);
        let mut posting_buf = [0u8; DAT_POSTING_SIZE as usize];

        let mut entries: Vec<(u64, Vec<(CbdbGameId, u32)>)> = Vec::with_capacity(entry_count);

        for i in 0..entry_count {
            let offset = header_offset + (i * entry_size) as u64;
            idx_reader.seek(SeekFrom::Start(offset))?;
            idx_reader.read_exact(&mut idx_buf[..entry_size])?;

            let key = match self.kind {
                IndexKind::Exact => u64::from_le_bytes(idx_buf[0..8].try_into().unwrap()),
                IndexKind::Mask => u16::from_le_bytes(idx_buf[0..2].try_into().unwrap()) as u64,
            };
            let (data_offset, count) = match self.kind {
                IndexKind::Exact => (
                    u32::from_le_bytes(idx_buf[8..12].try_into().unwrap()) as u64,
                    u32::from_le_bytes(idx_buf[12..16].try_into().unwrap()),
                ),
                IndexKind::Mask => (
                    u32::from_le_bytes(idx_buf[2..6].try_into().unwrap()) as u64,
                    u32::from_le_bytes(idx_buf[6..10].try_into().unwrap()),
                ),
            };

            let mut postings = Vec::with_capacity(count as usize);
            dat_reader.seek(SeekFrom::Start(data_offset))?;
            for _ in 0..count {
                dat_reader.read_exact(&mut posting_buf)?;
                let game_id = CbdbGameId(u32::from_le_bytes(posting_buf[0..4].try_into().unwrap()));
                let ply = u16::from_le_bytes(posting_buf[4..6].try_into().unwrap()) as u32;
                postings.push((game_id, ply));
            }

            entries.push((key, postings));
        }

        Ok(entries)
    }

    /// Merges all segments into a single segment, reducing file-handle overhead
    /// for queries.  This is a no-op when there are 0 or 1 segments.
    pub fn compact(&mut self, cancel: Option<&AtomicBool>) -> Result<()> {
        if self.segments.len() <= 1 {
            return Ok(());
        }

        // 1. Read all postings from every segment into a flat vec.
        let mut all: Vec<(u64, CbdbGameId, u32)> = Vec::new();
        for &seg_id in &self.segments {
            let entries = self.read_segment_postings(seg_id)?;
            for (key, postings) in entries {
                for (game_id, ply) in postings {
                    all.push((key, game_id, ply));
                }
            }
        }

        if all.is_empty() {
            for &id in &self.segments {
                let _ = fs::remove_file(self.segment_idx_path(id));
                let _ = fs::remove_file(self.segment_dat_path(id));
            }
            self.segments.clear();
            return self.write_manifest(&self.segments);
        }

        // 2. Sort by key (O(n log n)).
        all.sort_unstable_by_key(|entry| entry.0);

        // 3. Merge adjacent entries with the same key in a single linear pass.
        let mut merged: Vec<(u64, Vec<(CbdbGameId, u32)>)> = Vec::new();
        let mut i = 0;
        let cancel_check_interval = 200_000usize;
        while i < all.len() {
            if i % cancel_check_interval == 0 {
                if cancel.is_some_and(|f| f.load(Ordering::Relaxed)) {
                    return Err(crate::ChessBrowserError::Other(
                        "Import cancelled".into(),
                    ));
                }
            }
            let key = all[i].0;
            let mut postings = Vec::new();
            while i < all.len() && all[i].0 == key {
                postings.push((all[i].1, all[i].2));
                i += 1;
            }
            merged.push((key, postings));
        }

        // 4. Write the merged data as a single new segment.
        let seg_id = self.next_segment_id();
        let key_size = match self.kind {
            IndexKind::Exact => 8usize,
            IndexKind::Mask => 2usize,
        };
        let posting_size = DAT_POSTING_SIZE as usize;

        self.write_segment(seg_id, |dat| {
            let mut idx_entries: Vec<u8> = Vec::new();
            let mut offset: u64 = format::HEADER_SIZE as u64;

            for (key, postings) in &merged {
                let mut count = 0u32;
                for &(game_id, ply) in postings {
                    let mut buf = [0u8; DAT_POSTING_SIZE as usize];
                    buf[0..4].copy_from_slice(&game_id.0.to_le_bytes());
                    buf[4..6].copy_from_slice(&(ply as u16).to_le_bytes());
                    dat.write_all(&buf)?;
                    count += 1;
                }
                Self::push_idx_entry(&mut idx_entries, *key, offset, count, key_size);
                offset += count as u64 * posting_size as u64;
            }

            Ok(idx_entries)
        })?;

        // 5. Delete old segments and update manifest.
        for &old_id in &self.segments {
            let _ = fs::remove_file(self.segment_idx_path(old_id));
            let _ = fs::remove_file(self.segment_dat_path(old_id));
        }
        self.segments.clear();
        self.segments.push(seg_id);
        self.write_manifest(&self.segments)?;

        Ok(())
    }

    /// Returns the number of segments currently tracked.
    pub fn segment_count(&self) -> usize {
        self.segments.len()
    }

    pub fn query(&self, key: u64) -> Result<Vec<PositionPosting>> {
        let mut results = Vec::new();

        for &seg_id in &self.segments {
            results.extend(self.query_segment(seg_id, key)?);
        }

        Ok(results)
    }

    fn query_segment(&self, seg_id: SegmentId, key: u64) -> Result<Vec<PositionPosting>> {
        let idx_path = self.segment_idx_path(seg_id);
        let dat_path = self.segment_dat_path(seg_id);

        if !idx_path.exists() || !dat_path.exists() {
            return Ok(Vec::new());
        }

        let entry_size = match self.kind {
            IndexKind::Exact => EXACT_IDX_ENTRY_SIZE,
            IndexKind::Mask => MASK_IDX_ENTRY_SIZE,
        };

        let mut idx_file = File::open(&idx_path)?;
        Self::check_header(&mut idx_file, "segment index")?;

        let idx_len = idx_file.metadata()?.len();
        if idx_len == 0 {
            return Ok(Vec::new());
        }
        let entry_count = (idx_len as usize - format::HEADER_SIZE) / entry_size;

        let mut reader = BufReader::new(idx_file);
        let header_offset = format::HEADER_SIZE as u64;
        let mut lo = 0;
        let mut hi = entry_count;
        let mut buf = [0u8; EXACT_IDX_ENTRY_SIZE];

        while lo < hi {
            let mid = (lo + hi) / 2;
            let offset = header_offset + (mid * entry_size) as u64;
            reader.seek(SeekFrom::Start(offset))?;
            reader.read_exact(&mut buf[..entry_size])?;
            let mid_key = match self.kind {
                IndexKind::Exact => u64::from_le_bytes(buf[0..8].try_into().unwrap()),
                IndexKind::Mask => u16::from_le_bytes(buf[0..2].try_into().unwrap()) as u64,
            };
            if mid_key < key {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }

        if lo >= entry_count {
            return Ok(Vec::new());
        }

        let entry_offset = header_offset + (lo * entry_size) as u64;
        reader.seek(SeekFrom::Start(entry_offset))?;
        reader.read_exact(&mut buf[..entry_size])?;

        let entry_key = match self.kind {
            IndexKind::Exact => u64::from_le_bytes(buf[0..8].try_into().unwrap()),
            IndexKind::Mask => u16::from_le_bytes(buf[0..2].try_into().unwrap()) as u64,
        };
        if entry_key != key {
            return Ok(Vec::new());
        }

        let (data_offset, count) = match self.kind {
            IndexKind::Exact => (
                u32::from_le_bytes(buf[8..12].try_into().unwrap()) as u64,
                u32::from_le_bytes(buf[12..16].try_into().unwrap()),
            ),
            IndexKind::Mask => (
                u32::from_le_bytes(buf[2..6].try_into().unwrap()) as u64,
                u32::from_le_bytes(buf[6..10].try_into().unwrap()),
            ),
        };

        let mut dat_file = File::open(&dat_path)?;
        Self::check_header(&mut dat_file, "segment data")?;
        let mut dat = BufReader::new(dat_file);
        let mut results = Vec::with_capacity(count as usize);
        dat.seek(SeekFrom::Start(data_offset))?;

        let mut posting_buf = [0u8; DAT_POSTING_SIZE as usize];
        for _ in 0..count {
            dat.read_exact(&mut posting_buf)?;
            let game_id = CbdbGameId(u32::from_le_bytes(posting_buf[0..4].try_into().unwrap()));
            let ply = u16::from_le_bytes(posting_buf[4..6].try_into().unwrap());
            results.push(PositionPosting {
                game_id,
                ply: ply as u32,
            });
        }

        Ok(results)
    }
}
