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
pub struct PositionPosting {
    pub game_id: CbdbGameId,
    pub ply: u32,
}

pub struct PositionIndex {
    dir: PathBuf,
    segments: Vec<SegmentId>,
    kind: IndexKind,
    repaired: bool,
}

#[derive(Clone, Copy)]
struct SegmentEntry {
    key: u64,
    count: u32,
}

struct SegmentCursor {
    idx: BufReader<File>,
    dat: BufReader<File>,
    entry_size: usize,
    key_size: usize,
    remaining_entries: usize,
    current: Option<SegmentEntry>,
}

impl SegmentCursor {
    fn open(idx_path: &Path, dat_path: &Path, kind: IndexKind) -> Result<Option<Self>> {
        let entry_size = match kind {
            IndexKind::Exact => EXACT_IDX_ENTRY_SIZE,
            IndexKind::Mask => MASK_IDX_ENTRY_SIZE,
        };
        let key_size = match kind {
            IndexKind::Exact => 8,
            IndexKind::Mask => 2,
        };

        let mut idx_file = File::open(idx_path).map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                crate::ChessBrowserError::DatabaseCorrupt(format!(
                    "Database index segment is missing: {}",
                    idx_path.display()
                ))
            } else {
                crate::ChessBrowserError::Io(error)
            }
        })?;
        PositionIndex::check_header(&mut idx_file, "compact idx")?;
        let idx_len = idx_file.metadata()?.len();
        let entry_count = (idx_len as usize - format::HEADER_SIZE) / entry_size;
        if entry_count == 0 {
            return Ok(None);
        }

        let mut cursor = Self {
            idx: BufReader::new(idx_file),
            dat: BufReader::new(File::open(dat_path).map_err(|error| {
                if error.kind() == std::io::ErrorKind::NotFound {
                    crate::ChessBrowserError::DatabaseCorrupt(format!(
                        "Database index segment is missing: {}",
                        dat_path.display()
                    ))
                } else {
                    crate::ChessBrowserError::Io(error)
                }
            })?),
            entry_size,
            key_size,
            remaining_entries: entry_count,
            current: None,
        };
        PositionIndex::check_header(cursor.dat.get_mut(), "compact dat")?;
        cursor.advance()?;
        Ok(Some(cursor))
    }

    fn advance(&mut self) -> Result<()> {
        if self.remaining_entries == 0 {
            self.current = None;
            return Ok(());
        }

        let mut buf = [0u8; EXACT_IDX_ENTRY_SIZE];
        self.idx.read_exact(&mut buf[..self.entry_size])?;
        let key = if self.key_size == 8 {
            u64::from_le_bytes(buf[0..8].try_into().unwrap())
        } else {
            u16::from_le_bytes(buf[0..2].try_into().unwrap()) as u64
        };
        let (offset, count_offset) = if self.key_size == 8 { (8, 12) } else { (2, 6) };
        let offset = u32::from_le_bytes(buf[offset..offset + 4].try_into().unwrap()) as u64;
        let count = u32::from_le_bytes(buf[count_offset..count_offset + 4].try_into().unwrap());
        self.dat.seek(SeekFrom::Start(offset))?;
        self.current = Some(SegmentEntry { key, count });
        self.remaining_entries -= 1;
        Ok(())
    }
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
            repaired: false,
        })
    }

    pub fn open_existing(db_path: &Path, subdir: &str, kind: IndexKind) -> Result<Self> {
        let dir = db_path.join(subdir);
        if !dir.is_dir() {
            return Err(crate::ChessBrowserError::DatabaseCorrupt(format!(
                "Database is missing required index directory: {}",
                dir.display()
            )));
        }
        let manifest_segments = Self::read_manifest(&dir)?;
        let segments: Vec<_> = manifest_segments
            .iter()
            .copied()
            .filter(|&id| {
                dir.join(format!("seg_{id:05}.idx")).is_file()
                    && dir.join(format!("seg_{id:05}.dat")).is_file()
            })
            .collect();
        let repaired = segments.len() != manifest_segments.len();
        let index = Self {
            dir,
            segments,
            kind,
            repaired,
        };
        if repaired {
            index.write_manifest(&index.segments)?;
        }
        Self::cleanup_orphaned_segments(&index.dir, &index.segments)?;
        Ok(index)
    }

    pub(crate) fn was_repaired(&self) -> bool {
        self.repaired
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

    /// Merges all segments into a single segment, reducing file-handle overhead
    /// for queries.  This is a no-op when there are 0 or 1 segments.
    pub fn compact(&mut self, cancel: Option<&AtomicBool>) -> Result<()> {
        if self.segments.len() <= 1 {
            return Ok(());
        }

        // Segments are sorted by key, so merge their cursors directly from disk.
        // This keeps memory proportional to the number of segments rather than
        // to the total number of indexed positions.
        let seg_id = self.next_segment_id();
        let idx_path = self.segment_idx_path(seg_id);
        let dat_path = self.segment_dat_path(seg_id);
        let result = self.merge_segments_to(seg_id, &idx_path, &dat_path, cancel);
        if let Err(error) = result {
            let _ = fs::remove_file(&idx_path);
            let _ = fs::remove_file(&dat_path);
            return Err(error);
        }

        // Publish the new manifest before deleting old segments. If interrupted
        // after this point, old files are harmless orphans; if interrupted
        // before it, the old manifest still points to complete segments.
        let old_segments = self.segments.clone();
        self.segments.clear();
        self.segments.push(seg_id);
        self.write_manifest(&self.segments)?;

        for old_id in old_segments {
            let _ = fs::remove_file(self.segment_idx_path(old_id));
            let _ = fs::remove_file(self.segment_dat_path(old_id));
        }

        Ok(())
    }

    fn merge_segments_to(
        &self,
        _seg_id: SegmentId,
        idx_path: &Path,
        dat_path: &Path,
        cancel: Option<&AtomicBool>,
    ) -> Result<()> {
        let mut cursors = Vec::with_capacity(self.segments.len());
        for &segment_id in &self.segments {
            if let Some(cursor) = SegmentCursor::open(
                &self.segment_idx_path(segment_id),
                &self.segment_dat_path(segment_id),
                self.kind,
            )? {
                cursors.push(cursor);
            }
        }

        let mut dat = BufWriter::new(File::create(dat_path)?);
        Self::write_header(dat.get_mut())?;
        let mut idx = BufWriter::new(File::create(idx_path)?);
        Self::write_header(idx.get_mut())?;

        let mut output_offset = format::HEADER_SIZE as u64;
        let mut postings_written = 0usize;
        let mut posting_buf = [0u8; DAT_POSTING_SIZE as usize];

        while let Some(first) = cursors
            .iter()
            .enumerate()
            .filter_map(|(i, cursor)| cursor.current.map(|entry| (i, entry.key)))
            .min_by_key(|(_, key)| *key)
        {
            let key = first.1;
            let group_offset = output_offset;
            let mut group_count = 0u32;

            for cursor in &mut cursors {
                if cursor.current.is_none_or(|entry| entry.key != key) {
                    continue;
                }

                let count = cursor.current.unwrap().count;
                for _ in 0..count {
                    if postings_written.is_multiple_of(200_000)
                        && cancel.is_some_and(|flag| flag.load(Ordering::Relaxed))
                    {
                        return Err(crate::ChessBrowserError::Other("Import cancelled".into()));
                    }
                    cursor.dat.read_exact(&mut posting_buf)?;
                    dat.write_all(&posting_buf)?;
                    output_offset += DAT_POSTING_SIZE;
                    group_count += 1;
                    postings_written += 1;
                }
                cursor.advance()?;
            }

            let key_size = match self.kind {
                IndexKind::Exact => 8,
                IndexKind::Mask => 2,
            };
            let mut entry = Vec::with_capacity(if key_size == 8 { 16 } else { 10 });
            Self::push_idx_entry(&mut entry, key, group_offset, group_count, key_size);
            idx.write_all(&entry)?;
        }

        dat.flush()?;
        idx.flush()?;
        Ok(())
    }

    /// Returns the number of segments currently tracked.
    pub fn segment_count(&self) -> usize {
        self.segments.len()
    }

    pub fn query(&self, key: u64) -> Result<Vec<PositionPosting>> {
        let mut results = Vec::new();
        for posting in self.query_streaming(key)? {
            results.push(posting?);
        }
        Ok(results)
    }

    /// Streams every posting stored for `key` without collecting them:
    /// memory is bounded by the number of segments (one small run descriptor
    /// each), never by the size of the posting list itself.
    pub fn query_streaming(&self, key: u64) -> Result<PostingStream> {
        let mut runs = Vec::new();

        for &seg_id in &self.segments {
            if let Some(run) = self.locate_key(seg_id, key)? {
                runs.push(run);
            }
        }

        Ok(PostingStream {
            runs: runs.into_iter(),
            current: None,
        })
    }

    /// Binary-searches a segment's `.idx` for `key` and, if present, returns
    /// a descriptor of the contiguous posting run in the segment's `.dat`.
    fn locate_key(&self, seg_id: SegmentId, key: u64) -> Result<Option<PostingRun>> {
        let idx_path = self.segment_idx_path(seg_id);
        let dat_path = self.segment_dat_path(seg_id);

        if !idx_path.exists() || !dat_path.exists() {
            return Ok(None);
        }

        let entry_size = match self.kind {
            IndexKind::Exact => EXACT_IDX_ENTRY_SIZE,
            IndexKind::Mask => MASK_IDX_ENTRY_SIZE,
        };

        let mut idx_file = File::open(&idx_path)?;
        Self::check_header(&mut idx_file, "segment index")?;

        let idx_len = idx_file.metadata()?.len();
        if idx_len == 0 {
            return Ok(None);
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
            return Ok(None);
        }

        let entry_offset = header_offset + (lo * entry_size) as u64;
        reader.seek(SeekFrom::Start(entry_offset))?;
        reader.read_exact(&mut buf[..entry_size])?;

        let entry_key = match self.kind {
            IndexKind::Exact => u64::from_le_bytes(buf[0..8].try_into().unwrap()),
            IndexKind::Mask => u16::from_le_bytes(buf[0..2].try_into().unwrap()) as u64,
        };
        if entry_key != key {
            return Ok(None);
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

        Ok(Some(PostingRun {
            dat_path,
            data_offset,
            count,
        }))
    }
}

/// One contiguous posting run for a key inside a segment's `.dat` file.
struct PostingRun {
    dat_path: PathBuf,
    data_offset: u64,
    count: u32,
}

struct RunReader {
    dat: BufReader<File>,
    remaining: u32,
}

/// Lazy iterator over the postings matching one key across all segments.
/// Opens each segment's `.dat` only when its run is reached and reads
/// postings sequentially, so peak memory does not grow with list size.
pub struct PostingStream {
    runs: std::vec::IntoIter<PostingRun>,
    current: Option<RunReader>,
}

impl Iterator for PostingStream {
    type Item = Result<PositionPosting>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            if self.current.is_none() {
                let run = self.runs.next()?;
                let mut dat_file = match File::open(&run.dat_path) {
                    Ok(file) => file,
                    Err(e) => return Some(Err(e.into())),
                };
                if let Err(e) = PositionIndex::check_header(&mut dat_file, "segment data") {
                    return Some(Err(e));
                }
                let mut dat = BufReader::new(dat_file);
                if let Err(e) = dat.seek(SeekFrom::Start(run.data_offset)) {
                    return Some(Err(e.into()));
                }
                self.current = Some(RunReader {
                    dat,
                    remaining: run.count,
                });
            }

            let reader = self.current.as_mut().expect("run reader just assigned");
            if reader.remaining == 0 {
                self.current = None;
                continue;
            }

            let mut posting_buf = [0u8; DAT_POSTING_SIZE as usize];
            match reader.dat.read_exact(&mut posting_buf) {
                Ok(()) => {
                    reader.remaining -= 1;
                    return Some(Ok(PositionPosting {
                        game_id: CbdbGameId(u32::from_le_bytes(
                            posting_buf[0..4].try_into().unwrap(),
                        )),
                        ply: u16::from_le_bytes(posting_buf[4..6].try_into().unwrap()) as u32,
                    }));
                }
                Err(e) => {
                    self.current = None;
                    return Some(Err(e.into()));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    static TEST_COUNTER: AtomicU32 = AtomicU32::new(0);

    fn temp_path() -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "chess_browser_position_index_{}",
            TEST_COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        path
    }

    #[test]
    fn streaming_compaction_preserves_exact_postings() {
        let path = temp_path();
        let mut index = PositionIndex::open(&path, "positions", IndexKind::Exact).unwrap();

        for segment in 0..3 {
            let mut postings = vec![
                ExactPosting {
                    hash: 10,
                    game_id: CbdbGameId(segment),
                    ply: segment,
                },
                ExactPosting {
                    hash: 20,
                    game_id: CbdbGameId(segment),
                    ply: segment + 1,
                },
            ];
            index.append_exact_segment(&mut postings).unwrap();
        }

        let before = index.query(10).unwrap();
        index.compact(None).unwrap();

        assert_eq!(index.segment_count(), 1);
        assert_eq!(index.query(10).unwrap(), before);
        assert_eq!(index.query(20).unwrap().len(), 3);

        let _ = fs::remove_dir_all(path);
    }

    #[test]
    fn streaming_compaction_preserves_mask_postings() {
        let path = temp_path();
        let mut index = PositionIndex::open(&path, "mask", IndexKind::Mask).unwrap();

        for segment in 0..3 {
            let mut postings = vec![
                MaskPosting {
                    key: 7,
                    game_id: CbdbGameId(segment),
                    ply: segment as u16,
                },
                MaskPosting {
                    key: 9,
                    game_id: CbdbGameId(segment),
                    ply: (segment + 1) as u16,
                },
            ];
            index.append_mask_segment(&mut postings).unwrap();
        }

        let before = index.query(7).unwrap();
        index.compact(None).unwrap();

        assert_eq!(index.segment_count(), 1);
        assert_eq!(index.query(7).unwrap(), before);
        assert_eq!(index.query(9).unwrap().len(), 3);

        let _ = fs::remove_dir_all(path);
    }

    #[test]
    fn open_existing_repairs_manifest_with_missing_segments() {
        let path = temp_path();
        let mut index = PositionIndex::open(&path, "positions", IndexKind::Exact).unwrap();

        for segment in 0..3 {
            let mut postings = vec![ExactPosting {
                hash: segment as u64,
                game_id: CbdbGameId(segment),
                ply: 0,
            }];
            index.append_exact_segment(&mut postings).unwrap();
        }

        fs::remove_file(path.join("positions/seg_00001.idx")).unwrap();
        fs::remove_file(path.join("positions/seg_00001.dat")).unwrap();

        let repaired = PositionIndex::open_existing(&path, "positions", IndexKind::Exact).unwrap();
        assert!(repaired.was_repaired());
        assert_eq!(repaired.segment_count(), 2);
        assert!(
            !fs::read_to_string(path.join("positions/manifest"))
                .unwrap()
                .contains("seg_00001")
        );

        let _ = fs::remove_dir_all(path);
    }

    #[test]
    fn open_existing_repairs_each_missing_segment_file() {
        for missing_extension in ["idx", "dat"] {
            let path = temp_path();
            let mut index = PositionIndex::open(&path, "positions", IndexKind::Exact).unwrap();
            let mut postings = vec![ExactPosting {
                hash: 1,
                game_id: CbdbGameId(1),
                ply: 0,
            }];
            index.append_exact_segment(&mut postings).unwrap();

            fs::remove_file(path.join(format!("positions/seg_00000.{missing_extension}"))).unwrap();

            let repaired =
                PositionIndex::open_existing(&path, "positions", IndexKind::Exact).unwrap();
            assert!(repaired.was_repaired());
            assert_eq!(repaired.segment_count(), 0);
            let _ = fs::remove_dir_all(path);
        }
    }

    #[test]
    fn open_existing_removes_orphaned_segments() {
        let path = temp_path();
        let mut index = PositionIndex::open(&path, "positions", IndexKind::Exact).unwrap();
        let mut postings = vec![ExactPosting {
            hash: 1,
            game_id: CbdbGameId(1),
            ply: 0,
        }];
        index.append_exact_segment(&mut postings).unwrap();
        let orphan_idx = path.join("positions/seg_99999.idx");
        let orphan_dat = path.join("positions/seg_99999.dat");
        fs::write(&orphan_idx, b"orphan").unwrap();
        fs::write(&orphan_dat, b"orphan").unwrap();

        PositionIndex::open_existing(&path, "positions", IndexKind::Exact).unwrap();

        assert!(!orphan_idx.exists());
        assert!(!orphan_dat.exists());
        let _ = fs::remove_dir_all(path);
    }
}
