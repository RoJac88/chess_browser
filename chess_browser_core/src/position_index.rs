use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use xxhash_rust::xxh3::{Xxh3, xxh3_64};

use crate::{Result, format, types::CbdbGameId};

type SegmentId = u32;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum IndexKind {
    Exact,
    Mask,
}

impl IndexKind {
    /// Component id stored in this index's segment headers.
    pub(crate) fn component(self) -> u16 {
        match self {
            IndexKind::Exact => format::component::EXACT_INDEX,
            IndexKind::Mask => format::component::MASK_INDEX,
        }
    }
}

const DAT_POSTING_SIZE: u64 = 6; // game_id u32 + ply u16
const EXACT_IDX_ENTRY_SIZE: usize = 16; // hash u64 + offset u32 + count u32
const MASK_IDX_ENTRY_SIZE: usize = 10; // key u16 + offset u32 + count u32

/// Progress tracker for segment merges. Counts distinct key groups against a
/// pre-computed total and invokes the observer at a bounded rate so the
/// callback cost stays negligible even for multi-gigabyte indexes.
struct MergeProgress<'a> {
    total: u64,
    done: u64,
    sink: Option<&'a mut dyn FnMut(u64, u64)>,
}

impl<'a> MergeProgress<'a> {
    fn new(total: u64, sink: Option<&'a mut dyn FnMut(u64, u64)>) -> Self {
        Self {
            total,
            done: 0,
            sink,
        }
    }

    fn tick(&mut self) {
        self.done += 1;
        if self.done.is_multiple_of(4096) {
            self.report();
        }
    }

    fn finish(&mut self) {
        self.report();
    }

    fn report(&mut self) {
        if let Some(sink) = self.sink.as_deref_mut() {
            sink(self.done.min(self.total), self.total);
        }
    }
}

/// Writer wrapper that computes the xxh3-64 of everything written, so an
/// immutable segment file's payload checksum comes free during the write.
struct HashingWriter<W: Write> {
    inner: W,
    hasher: Xxh3,
}

impl<W: Write> HashingWriter<W> {
    fn new(inner: W) -> Self {
        Self {
            inner,
            hasher: Xxh3::new(),
        }
    }

    fn checksum(&self) -> u64 {
        self.hasher.digest()
    }
}

impl<W: Write> Write for HashingWriter<W> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let n = self.inner.write(buf)?;
        self.hasher.update(&buf[..n]);
        Ok(n)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}

/// Read/Seek over a segment file, backed by an mmap when possible and by a
/// buffered file handle otherwise. Query paths touch many small ranges, so
/// avoiding per-lookup syscalls is a significant win at scale.
enum DataBackend {
    Mmap(MmapCursor),
    Buffered(BufReader<File>),
}

struct MmapCursor {
    map: std::sync::Arc<memmap2::Mmap>,
    pos: u64,
}

impl Read for MmapCursor {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let end = (self.pos as usize + buf.len()).min(self.map.len());
        if self.pos as usize >= end {
            return Ok(0);
        }
        let n = end - self.pos as usize;
        buf[..n].copy_from_slice(&self.map[self.pos as usize..end]);
        self.pos += n as u64;
        Ok(n)
    }
}

impl Seek for MmapCursor {
    fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
        let new = match pos {
            SeekFrom::Start(p) => p as i64,
            SeekFrom::Current(d) => self.pos as i64 + d,
            SeekFrom::End(d) => self.map.len() as i64 + d,
        };
        self.pos = new.max(0) as u64;
        Ok(self.pos)
    }
}

impl Read for DataBackend {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            DataBackend::Mmap(c) => c.read(buf),
            DataBackend::Buffered(r) => r.read(buf),
        }
    }
}

impl Seek for DataBackend {
    fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
        match self {
            DataBackend::Mmap(c) => c.seek(pos),
            DataBackend::Buffered(r) => r.seek(pos),
        }
    }
}

/// Validates a `.dat` header and returns its read backend positioned at 0.
fn open_run_backend(path: &Path, kind: IndexKind) -> Result<DataBackend> {
    let mut file = File::open(path)?;
    PositionIndex::check_header(&mut file, "segment data", kind)?;
    drop(file);
    Ok(open_backend(path))
}

fn open_backend(path: &Path) -> DataBackend {
    match File::open(path).and_then(|file| {
        let len = file.metadata()?.len();
        // Tiny files gain nothing from mapping overhead.
        if len < 64 * 1024 {
            return Err(std::io::Error::other("too small to map"));
        }
        let mmap = unsafe { memmap2::Mmap::map(&file) }?;
        Ok(std::sync::Arc::new(mmap))
    }) {
        Ok(map) => DataBackend::Mmap(MmapCursor { map, pos: 0 }),
        Err(_) => DataBackend::Buffered(BufReader::new(
            File::open(path).unwrap_or_else(|e| panic!("file vanished: {e}")),
        )),
    }
}

/// Per-segment key filters (`seg_NNNNN.flt`): exact segments carry a bloom
/// filter over their position hashes; mask segments carry a 768-bit presence
/// bitmap over piece-square keys (no false positives — there are only 768
/// distinct keys).
mod segment_filter {
    use super::*;

    pub(crate) const EXACT_BLOOM_K: u32 = 4;

    pub(crate) fn path_for(dir: &Path, seg_id: SegmentId) -> PathBuf {
        dir.join(format!("seg_{seg_id:05}.flt"))
    }

    /// Builds a bloom filter over `keys` (~12 bits/key, ≈0.5% FPR at k=4).
    pub(crate) fn build_exact(keys: &[u64]) -> Vec<u8> {
        let n = keys.len().max(1);
        let m_bits = ((n * 12).next_power_of_two() as u64).max(1024);
        let m_bytes = (m_bits / 8) as usize;
        let mut bits = vec![0u8; m_bytes];
        for &key in keys {
            let le = key.to_le_bytes();
            let h1 = xxh3_64(&le);
            let h2 = xxhash_rust::xxh3::xxh3_64_with_seed(&le, 0x9E37_79B9_7F4A_7C15);
            for i in 0..EXACT_BLOOM_K as u64 {
                let idx = (h1.wrapping_add(i.wrapping_mul(h2))) % m_bits;
                bits[(idx / 8) as usize] |= 1 << (idx % 8);
            }
        }
        let mut out = Vec::with_capacity(m_bytes + 12);
        out.extend_from_slice(b"BF1");
        out.extend_from_slice(&(m_bits as u32).to_le_bytes());
        out.extend_from_slice(&EXACT_BLOOM_K.to_le_bytes());
        out.extend_from_slice(&bits);
        out
    }

    pub(crate) fn build_mask_bitmap(keys: &[u64]) -> Vec<u8> {
        let mut bitmap = [0u8; 96];
        for &key in keys {
            if key < 768 {
                bitmap[(key / 8) as usize] |= 1 << (key % 8);
            }
        }
        let mut out = Vec::with_capacity(97);
        out.extend_from_slice(b"MB1");
        out.extend_from_slice(&bitmap);
        out
    }

    /// Returns false when the filter proves the key cannot be present.
    /// Missing/unreadable filters are permissive.
    pub(crate) fn allows(dir: &Path, seg_id: SegmentId, kind: IndexKind, key: u64) -> bool {
        let path = path_for(dir, seg_id);
        let bytes = match std::fs::read(&path) {
            Ok(bytes) => bytes,
            Err(_) => return true,
        };
        match kind {
            IndexKind::Exact => {
                if bytes.len() < 11 || &bytes[0..3] != b"BF1" {
                    return true;
                }
                let m_bits = u32::from_le_bytes(bytes[3..7].try_into().unwrap()) as u64;
                let k = bytes[7] as u64;
                let le = key.to_le_bytes();
                let h1 = xxh3_64(&le);
                let h2 = xxhash_rust::xxh3::xxh3_64_with_seed(&le, 0x9E37_79B9_7F4A_7C15);
                for i in 0..k {
                    let idx = (h1.wrapping_add(i.wrapping_mul(h2))) % m_bits;
                    if bytes[11 + (idx / 8) as usize] & (1 << (idx % 8)) == 0 {
                        return false;
                    }
                }
                true
            }
            IndexKind::Mask => {
                if bytes.len() < 97 || &bytes[0..3] != b"MB1" || key >= 768 {
                    return true;
                }
                bytes[3 + (key / 8) as usize] & (1 << (key % 8)) != 0
            }
        }
    }

    pub(crate) fn write(dir: &Path, seg_id: SegmentId, bytes: &[u8]) -> Result<()> {
        crate::storage::atomic_write(&path_for(dir, seg_id), bytes)?;
        Ok(())
    }
}

/// Flushes a hashed segment writer and patches its header with the payload
/// checksum, turning the SEALED flag into a valid claim.
fn seal_dat_segment(dat: BufWriter<HashingWriter<File>>, checksum: u64) -> Result<()> {
    let hashing = dat
        .into_inner()
        .map_err(|e| crate::ChessBrowserError::Io(e.into_error()))?;
    let mut file = hashing.inner;
    file.seek(SeekFrom::Start(16))?;
    file.write_all(&checksum.to_le_bytes())?;
    file.sync_data()?;
    Ok(())
}

pub(crate) struct ExactPosting {
    pub hash: u64,
    pub game_id: CbdbGameId,
    pub ply: u32,
}

/// One deduplicated game id stored under a piece-square key. Mask groups are
/// sorted ascending and delta-varint encoded, so a posting carries no ply:
/// the index answers "which games ever had this piece-square configuration",
/// and same-position verification is done at query time by replaying the
/// candidate games.
pub(crate) struct MaskPosting {
    pub key: u16,
    pub game_id: CbdbGameId,
}

pub(crate) fn write_varint<W: Write + ?Sized>(w: &mut W, mut value: u32) -> Result<usize> {
    let mut written = 0;
    loop {
        let byte = (value as u8) & 0x7f;
        value >>= 7;
        if value == 0 {
            w.write_all(&[byte])?;
            return Ok(written + 1);
        }
        w.write_all(&[byte | 0x80])?;
        written += 1;
    }
}

pub(crate) fn read_varint<R: Read + ?Sized>(r: &mut R) -> Result<u32> {
    let mut value = 0u32;
    let mut shift = 0;
    loop {
        let mut byte = [0u8; 1];
        r.read_exact(&mut byte)?;
        value |= ((byte[0] & 0x7f) as u32) << shift;
        if byte[0] & 0x80 == 0 {
            return Ok(value);
        }
        shift += 7;
        if shift >= 35 {
            return Err(crate::ChessBrowserError::DatabaseCorrupt(
                "mask index group contains a truncated or oversized varint".into(),
            ));
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PositionPosting {
    pub game_id: CbdbGameId,
    pub ply: u32,
    /// Segment the posting was read from. Incremental maintenance uses
    /// this to apply per-generation tombstones; consumers should not
    /// depend on it.
    pub(crate) segment: SegmentId,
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
    segment: SegmentId,
}

impl SegmentCursor {
    fn open(
        idx_path: &Path,
        dat_path: &Path,
        kind: IndexKind,
        segment: SegmentId,
    ) -> Result<Option<Self>> {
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
        PositionIndex::check_header(&mut idx_file, "compact idx", kind)?;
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
            segment,
        };
        PositionIndex::check_header(cursor.dat.get_mut(), "compact dat", kind)?;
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

    /// Copies the current exact group's postings to `out` verbatim, returning
    /// the number of bytes written.
    fn copy_exact_group_to(&mut self, out: &mut impl Write) -> Result<u64> {
        let count = self.current.expect("cursor has a current group").count;
        let mut remaining = count as u64 * DAT_POSTING_SIZE;
        let mut buf = [0u8; 8192];
        while remaining > 0 {
            let chunk = remaining.min(buf.len() as u64) as usize;
            self.dat.read_exact(&mut buf[..chunk])?;
            out.write_all(&buf[..chunk])?;
            remaining -= chunk as u64;
        }
        Ok(count as u64 * DAT_POSTING_SIZE)
    }

    /// Like [`Self::copy_exact_group_to`] but drops postings shadowed by a
    /// tombstone generation: a posting survives unless its game id has an
    /// entry whose `valid_from` segment is newer than this cursor's own
    /// segment.
    fn copy_exact_group_filtered(
        &mut self,
        out: &mut impl Write,
        skip: &std::collections::HashMap<u32, u32>,
    ) -> Result<u64> {
        let count = self.current.expect("cursor has a current group").count;
        let mut buf = [0u8; DAT_POSTING_SIZE as usize];
        let mut written = 0u64;
        for _ in 0..count {
            self.dat.read_exact(&mut buf)?;
            let game_id = u32::from_le_bytes(buf[0..4].try_into().unwrap());
            if skip
                .get(&game_id)
                .is_some_and(|&valid_from| self.segment < valid_from)
            {
                continue;
            }
            out.write_all(&buf)?;
            written += DAT_POSTING_SIZE;
        }
        Ok(written)
    }

    /// Decodes the current mask group's game ids into `out`. Ids are
    /// ascending within the group.
    fn read_mask_group_into(&mut self, out: &mut Vec<u32>) -> Result<()> {
        let count = self.current.expect("cursor has a current group").count;
        let mut prev: Option<u32> = None;
        for _ in 0..count {
            let delta = read_varint(&mut self.dat)?;
            let id = prev.map_or(delta, |p| p.wrapping_add(delta));
            prev = Some(id);
            out.push(id);
        }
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

    /// Segment count per the directory's manifest, without opening the index.
    /// Missing or unreadable manifests count as zero segments; used by status
    /// reporting on databases that may not even be openable.
    pub(crate) fn segment_count_on_disk(dir: &Path) -> usize {
        Self::read_manifest(dir)
            .map(|segments| segments.len())
            .unwrap_or(0)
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

        let mut content = String::new();
        content.push_str("# segment manifest\n");
        for &id in segments {
            content.push_str(&format!("seg_{id:05}\n"));
        }

        crate::storage::atomic_write(&manifest_path, content.as_bytes())?;

        Ok(())
    }

    fn check_header(f: &mut File, file_type: &str, kind: IndexKind) -> Result<()> {
        match format::peek_header(f)? {
            format::RawHeader::Current(header) => {
                if header.component_id != kind.component() {
                    return Err(crate::ChessBrowserError::InvalidFormat(format!(
                        "segment {file_type} carries the wrong component id"
                    )));
                }
                // Payload checksums are validated by `verify --deep`, not on
                // every open: queries binary-search these files constantly
                // and a full hash per lookup would dominate query cost.
                header.ensure_current()
            }
            format::RawHeader::Legacy { version } => {
                Err(crate::ChessBrowserError::IncompatibleVersion {
                    found: version,
                    supported: format::CURRENT_VERSION,
                })
            }
        }
    }

    fn write_header(f: &mut impl Write, kind: IndexKind) -> Result<()> {
        f.write_all(&format::Header::new(kind.component()).encode())?;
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
                if let Some(id) = Self::parse_segment_name(&stem_str)
                    && !live_set.contains(&id)
                {
                    fs::remove_file(&path)?;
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
    /// file containing the returned index entries. Both payloads are hashed
    /// as they are written and their headers sealed with the checksum.
    fn write_segment(
        &mut self,
        seg_id: SegmentId,
        build: impl FnOnce(&mut dyn Write) -> Result<Vec<u8>>,
    ) -> Result<()> {
        let idx_path = self.segment_idx_path(seg_id);
        let dat_path = self.segment_dat_path(seg_id);

        let mut dat = BufWriter::new(HashingWriter::new(File::create(&dat_path)?));
        Self::write_header(dat.get_mut(), self.kind)?;
        let idx_entries = build(&mut dat)?;
        let dat_checksum = dat.get_ref().checksum();
        seal_dat_segment(dat, dat_checksum)?;

        let idx_checksum = xxh3_64(&idx_entries);
        let mut idx_file = File::create(&idx_path)?;
        let header = format::Header::new(self.kind.component()).sealed(idx_checksum);
        idx_file.write_all(&header.encode())?;
        idx_file.write_all(&idx_entries)?;
        idx_file.sync_data()?;

        self.finish_segment(seg_id)
    }

    /// Appends a segment for the exact-position index.
    /// Postings are sorted in place by position hash.
    pub fn append_exact_segment(&mut self, postings: &mut [ExactPosting]) -> Result<SegmentId> {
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
        })?;
        self.write_filter_from_idx(seg_id, &self.segment_idx_path(seg_id))?;
        Ok(seg_id)
    }

    /// Appends a segment for the deduplicated piece-square mask index.
    /// Postings are sorted by (key, game_id) and duplicate ids are dropped;
    /// each key group is stored as ascending delta-varint game ids.
    pub fn append_mask_segment(&mut self, postings: &mut [MaskPosting]) -> Result<SegmentId> {
        postings.sort_unstable_by_key(|p| (p.key, p.game_id));

        // Compact duplicates in place: the same (key, game_id) can be pushed
        // more than once when callers replay a game's positions naively.
        let mut unique = 0usize;
        for i in 1..postings.len() {
            if postings[i].key != postings[unique].key
                || postings[i].game_id != postings[unique].game_id
            {
                unique += 1;
                postings.swap(unique, i);
            }
        }
        let n = if postings.is_empty() { 0 } else { unique + 1 };

        let seg_id = self.next_segment_id();
        self.write_segment(seg_id, |dat| {
            let mut idx_entries: Vec<u8> = Vec::new();
            let mut offset: u64 = format::HEADER_SIZE as u64;
            let mut i = 0;

            while i < n {
                let key = postings[i].key as u64;
                let group_offset = offset;
                let mut count = 0u32;
                let mut prev: Option<u32> = None;
                while i < n && postings[i].key as u64 == key {
                    let id = postings[i].game_id.0;
                    offset += match prev {
                        None => write_varint(dat, id)?,
                        Some(p) => write_varint(dat, id - p)?,
                    } as u64;
                    prev = Some(id);
                    count += 1;
                    i += 1;
                }
                Self::push_idx_entry(&mut idx_entries, key, group_offset, count, 2);
            }

            Ok(idx_entries)
        })?;
        self.write_filter_from_idx(seg_id, &self.segment_idx_path(seg_id))?;
        Ok(seg_id)
    }

    /// Writes `seg_{id}.flt` by replaying the keys of a freshly written
    /// `.idx` file. Filters are optional: queries treat a missing file as an
    /// unconditional pass.
    fn write_filter_from_idx(&self, seg_id: SegmentId, idx_path: &Path) -> Result<()> {
        let mut file = File::open(idx_path)?;
        match format::peek_header(&mut file)? {
            format::RawHeader::Current(_) => {}
            _ => return Ok(()),
        }
        let len = file.metadata()?.len();
        let payload_len = len.saturating_sub(format::HEADER_SIZE as u64);
        let (stride, key_width) = match self.kind {
            IndexKind::Exact => (EXACT_IDX_ENTRY_SIZE, 8usize),
            IndexKind::Mask => (MASK_IDX_ENTRY_SIZE, 2usize),
        };
        if payload_len % stride as u64 != 0 {
            return Ok(());
        }
        let count = (payload_len / stride as u64) as usize;
        let mut reader = BufReader::new(file);
        reader.seek(SeekFrom::Start(format::HEADER_SIZE as u64))?;
        let mut keys = Vec::with_capacity(count);
        let mut buf = vec![0u8; stride];
        for _ in 0..count {
            if reader.read_exact(&mut buf).is_err() {
                break;
            }
            let key = if key_width == 8 {
                u64::from_le_bytes(buf[0..8].try_into().unwrap())
            } else {
                u16::from_le_bytes(buf[0..2].try_into().unwrap()) as u64
            };
            keys.push(key);
        }
        let bytes = match self.kind {
            IndexKind::Exact => segment_filter::build_exact(&keys),
            IndexKind::Mask => segment_filter::build_mask_bitmap(&keys),
        };
        segment_filter::write(&self.dir, seg_id, &bytes)
    }

    /// Regenerates missing key filters for active segments. Filters are
    /// optional sidecars: queries treat a missing file as an unconditional
    /// pass, so backfilling is purely a performance repair and never affects
    /// results. Returns how many filters were written.
    pub fn backfill_filters(&self) -> Result<usize> {
        let mut written = 0usize;
        for &seg_id in &self.segments {
            if !segment_filter::path_for(&self.dir, seg_id).exists() {
                self.write_filter_from_idx(seg_id, &self.segment_idx_path(seg_id))?;
                written += 1;
            }
        }
        Ok(written)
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
    /// for queries. This is a no-op when there are 0 or 1 segments; the
    /// return value reports whether a merge ran (`false` = no-op).
    ///
    /// `skip_game_ids`, when provided, excludes every posting belonging to
    /// those games from the merged output — this is how tombstoned postings
    /// from incrementally-maintained games are physically removed.
    pub fn compact(
        &mut self,
        cancel: Option<&AtomicBool>,
        skip_game_ids: Option<&std::collections::HashMap<u32, u32>>,
    ) -> Result<bool> {
        self.compact_with_progress(cancel, skip_game_ids, None)
    }

    /// Like [`Self::compact`] but reports merge progress as `(keys_done,
    /// keys_total)` — one tick per distinct key group merged.
    pub fn compact_with_progress(
        &mut self,
        cancel: Option<&AtomicBool>,
        skip_game_ids: Option<&std::collections::HashMap<u32, u32>>,
        progress: Option<&mut dyn FnMut(u64, u64)>,
    ) -> Result<bool> {
        if self.segments.len() <= 1 {
            return Ok(false);
        }

        // Segments are sorted by key, so merge their cursors directly from disk.
        // This keeps memory proportional to the number of segments rather than
        // to the total number of indexed positions.
        let seg_id = self.next_segment_id();
        let idx_path = self.segment_idx_path(seg_id);
        let dat_path = self.segment_dat_path(seg_id);
        let result = self.merge_segments_to(
            seg_id,
            &idx_path,
            &dat_path,
            cancel,
            skip_game_ids,
            progress,
        );
        if let Err(error) = result {
            let _ = fs::remove_file(&idx_path);
            let _ = fs::remove_file(&dat_path);
            return Err(error);
        }

        // Refresh the merged segment's key filter before publishing it.
        let _ = self.write_filter_from_idx(seg_id, &self.segment_idx_path(seg_id));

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

        Ok(true)
    }

    fn merge_segments_to(
        &self,
        _seg_id: SegmentId,
        idx_path: &Path,
        dat_path: &Path,
        cancel: Option<&AtomicBool>,
        skip_game_ids: Option<&std::collections::HashMap<u32, u32>>,
        progress: Option<&mut dyn FnMut(u64, u64)>,
    ) -> Result<()> {
        let mut cursors = Vec::with_capacity(self.segments.len());
        for &segment_id in &self.segments {
            if let Some(cursor) = SegmentCursor::open(
                &self.segment_idx_path(segment_id),
                &self.segment_dat_path(segment_id),
                self.kind,
                segment_id,
            )? {
                cursors.push(cursor);
            }
        }

        // Distinct key groups still unread across every cursor; the merge
        // consumes exactly one group per loop iteration.
        let keys_total: u64 = cursors
            .iter()
            .map(|cursor| cursor.remaining_entries as u64)
            .sum();
        let mut progress = MergeProgress::new(keys_total, progress);

        let mut dat = BufWriter::new(HashingWriter::new(File::create(dat_path)?));
        Self::write_header(dat.get_mut(), self.kind)?;
        let mut idx_entries: Vec<u8> = Vec::new();
        {
            let mut idx = &mut idx_entries;
            match self.kind {
                IndexKind::Exact => Self::merge_exact_cursors(
                    cursors,
                    &mut dat,
                    &mut idx,
                    cancel,
                    skip_game_ids,
                    &mut progress,
                )?,
                IndexKind::Mask => Self::merge_mask_cursors(
                    cursors,
                    &mut dat,
                    &mut idx,
                    cancel,
                    skip_game_ids,
                    &mut progress,
                )?,
            }
        }
        progress.finish();

        let dat_checksum = dat.get_ref().checksum();
        seal_dat_segment(dat, dat_checksum)?;

        let mut idx_file = File::create(idx_path)?;
        let header = format::Header::new(self.kind.component()).sealed(xxh3_64(&idx_entries));
        idx_file.write_all(&header.encode())?;
        idx_file.write_all(&idx_entries)?;
        idx_file.sync_data()?;
        Ok(())
    }

    /// K-way merge for exact segments: postings are fixed-size and each
    /// key's group is already ascending, so groups are copied verbatim.
    fn merge_exact_cursors(
        mut cursors: Vec<SegmentCursor>,
        dat: &mut BufWriter<HashingWriter<File>>,
        idx: &mut dyn Write,
        cancel: Option<&AtomicBool>,
        skip_game_ids: Option<&std::collections::HashMap<u32, u32>>,
        progress: &mut MergeProgress,
    ) -> Result<()> {
        let mut postings_written = 0usize;
        let mut output_offset = format::HEADER_SIZE as u64;

        while let Some(first) = Self::min_cursor_key(&cursors) {
            let group_offset = output_offset;
            let mut group_count = 0u32;

            for cursor in &mut cursors {
                if cursor.current.is_none_or(|entry| entry.key != first) {
                    continue;
                }

                if postings_written.is_multiple_of(200_000)
                    && cancel.is_some_and(|flag| flag.load(Ordering::Relaxed))
                {
                    return Err(crate::ChessBrowserError::Other(
                        "Operation cancelled".into(),
                    ));
                }
                let written = match skip_game_ids {
                    None => cursor.copy_exact_group_to(dat)?,
                    Some(skip) => cursor.copy_exact_group_filtered(dat, skip)?,
                };
                output_offset += written;
                group_count += (written / DAT_POSTING_SIZE) as u32;
                postings_written += cursor.current.unwrap().count as usize;
                cursor.advance()?;
            }
            progress.tick();

            let mut entry = Vec::with_capacity(EXACT_IDX_ENTRY_SIZE);
            Self::push_idx_entry(&mut entry, first, group_offset, group_count, 8);
            idx.write_all(&entry)?;
        }
        Ok(())
    }

    /// K-way merge for mask segments. Game id ranges are not globally ordered
    /// across segments (parallel rebuilds flush worker batches in arrival
    /// order), so each key's contributions are gathered, sorted, deduplicated
    /// and re-encoded as one ascending delta-varint group. Memory is bounded
    /// by the largest single key group, not by the total index size.
    fn merge_mask_cursors(
        mut cursors: Vec<SegmentCursor>,
        dat: &mut BufWriter<HashingWriter<File>>,
        idx: &mut dyn Write,
        cancel: Option<&AtomicBool>,
        skip_game_ids: Option<&std::collections::HashMap<u32, u32>>,
        progress: &mut MergeProgress,
    ) -> Result<()> {
        let mut ids: Vec<u32> = Vec::new();
        let mut postings_written = 0usize;
        let mut output_offset = format::HEADER_SIZE as u64;

        while let Some(first) = Self::min_cursor_key(&cursors) {
            if postings_written.is_multiple_of(200_000)
                && cancel.is_some_and(|flag| flag.load(Ordering::Relaxed))
            {
                return Err(crate::ChessBrowserError::Other(
                    "Operation cancelled".into(),
                ));
            }

            ids.clear();
            for cursor in &mut cursors {
                if cursor.current.is_none_or(|entry| entry.key != first) {
                    continue;
                }
                postings_written += cursor.current.unwrap().count as usize;
                cursor.read_mask_group_into(&mut ids)?;
                // Generational tombstones: drop this segment's ids that a
                // newer delta segment already supersedes.
                if let Some(skip) = skip_game_ids {
                    let segment = cursor.segment;
                    ids.retain(|id| skip.get(id).is_none_or(|&valid_from| segment >= valid_from));
                }
                cursor.advance()?;
            }
            progress.tick();
            ids.sort_unstable();
            ids.dedup();

            let group_offset = output_offset;
            let mut prev: Option<u32> = None;
            for &id in &ids {
                output_offset += match prev {
                    None => write_varint(dat, id)?,
                    Some(p) => write_varint(dat, id - p)?,
                } as u64;
                prev = Some(id);
            }

            let mut entry = Vec::with_capacity(MASK_IDX_ENTRY_SIZE);
            Self::push_idx_entry(&mut entry, first, group_offset, ids.len() as u32, 2);
            idx.write_all(&entry)?;
        }
        Ok(())
    }

    fn min_cursor_key(cursors: &[SegmentCursor]) -> Option<u64> {
        cursors
            .iter()
            .filter_map(|cursor| cursor.current.map(|entry| entry.key))
            .min()
    }

    /// Returns the number of segments currently tracked.
    pub fn segment_count(&self) -> usize {
        self.segments.len()
    }

    /// Exact-index lookup: streams every posting (game, ply) stored under
    /// `hash`. Memory is bounded by the number of segments (one small run
    /// descriptor each), never by the size of the posting list itself.
    pub fn query_streaming(&self, key: u64) -> Result<PostingStream> {
        debug_assert_eq!(self.kind, IndexKind::Exact);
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

    /// Streams the deduplicated game ids stored under a mask key without
    /// collecting them; peak memory is one varint at a time plus the run
    /// descriptors.
    pub fn stream_ids(&self, key: u64) -> Result<IdStream> {
        debug_assert_eq!(self.kind, IndexKind::Mask);
        let mut runs = Vec::new();

        for &seg_id in &self.segments {
            if let Some(run) = self.locate_key(seg_id, key)? {
                runs.push(run);
            }
        }

        Ok(IdStream {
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

        // Cheap negative lookups: a bloom/bitmap filter can prove absence
        // without touching the index at all.
        if !segment_filter::allows(&self.dir, seg_id, self.kind, key) {
            return Ok(None);
        }

        let entry_size = match self.kind {
            IndexKind::Exact => EXACT_IDX_ENTRY_SIZE,
            IndexKind::Mask => MASK_IDX_ENTRY_SIZE,
        };

        let mut idx_file = File::open(&idx_path)?;
        Self::check_header(&mut idx_file, "segment index", self.kind)?;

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
            kind: self.kind,
            segment: seg_id,
        }))
    }
}

/// One contiguous posting run for a key inside a segment's `.dat` file.
struct PostingRun {
    dat_path: PathBuf,
    data_offset: u64,
    count: u32,
    kind: IndexKind,
    segment: SegmentId,
}

struct RunReader {
    dat: BufReader<File>,
    remaining: u32,
    segment: SegmentId,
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
                if let Err(e) = PositionIndex::check_header(&mut dat_file, "segment data", run.kind)
                {
                    return Some(Err(e));
                }
                let mut dat = BufReader::new(dat_file);
                if let Err(e) = dat.seek(SeekFrom::Start(run.data_offset)) {
                    return Some(Err(e.into()));
                }
                self.current = Some(RunReader {
                    dat,
                    remaining: run.count,
                    segment: run.segment,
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
                        segment: reader.segment,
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

/// Lazy iterator over the deduplicated game ids stored under one mask key
/// across all segments. Each run's group is a delta-varint sequence that is
/// decoded incrementally, so peak memory does not grow with list size.
pub struct IdStream {
    runs: std::vec::IntoIter<PostingRun>,
    current: Option<IdRunReader>,
}

struct IdRunReader {
    dat: DataBackend,
    remaining: u32,
    prev: Option<u32>,
    segment: SegmentId,
}

impl Iterator for IdStream {
    /// `(segment_id, game_id)` pairs; the segment supports per-generation
    /// tombstone filtering upstream.
    type Item = Result<(SegmentId, u32)>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            if self.current.is_none() {
                let run = self.runs.next()?;
                match open_run_backend(&run.dat_path, run.kind) {
                    Ok(dat) => {
                        self.current = Some(IdRunReader {
                            dat,
                            remaining: run.count,
                            prev: None,
                            segment: run.segment,
                        })
                    }
                    Err(e) => return Some(Err(e)),
                }
                if let DataBackend::Mmap(cursor) = &mut self.current.as_mut().unwrap().dat {
                    cursor.pos = run.data_offset;
                } else if let Err(e) = self
                    .current
                    .as_mut()
                    .unwrap()
                    .dat
                    .seek(SeekFrom::Start(run.data_offset))
                {
                    return Some(Err(e.into()));
                }
            }

            let reader = self.current.as_mut().expect("run reader just assigned");
            if reader.remaining == 0 {
                self.current = None;
                continue;
            }

            match read_varint(&mut reader.dat) {
                Ok(delta) => {
                    reader.remaining -= 1;
                    let id = reader.prev.map_or(delta, |p| p.wrapping_add(delta));
                    reader.prev = Some(id);
                    return Some(Ok((reader.segment, id)));
                }
                Err(e) => {
                    self.current = None;
                    return Some(Err(e));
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

    fn query_ids(index: &PositionIndex, key: u64) -> Vec<CbdbGameId> {
        index
            .stream_ids(key)
            .unwrap()
            .map(|item| item.map(|(_, id)| CbdbGameId(id)))
            .collect::<Result<Vec<_>>>()
            .unwrap()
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

        let collect = |index: &PositionIndex, key: u64| -> Vec<(u32, u32)> {
            index
                .query_streaming(key)
                .unwrap()
                .map(|item| item.map(|posting| (posting.game_id.0, posting.ply)))
                .collect::<Result<Vec<_>>>()
                .unwrap()
        };
        let before = collect(&index, 10);
        index.compact(None, None).unwrap();

        assert_eq!(index.segment_count(), 1);
        assert_eq!(collect(&index, 10), before);
        assert_eq!(collect(&index, 20).len(), 3);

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
                },
                // Duplicate id for the same key: must collapse to one entry.
                MaskPosting {
                    key: 7,
                    game_id: CbdbGameId(segment),
                },
                MaskPosting {
                    key: 9,
                    game_id: CbdbGameId(segment),
                },
            ];
            index.append_mask_segment(&mut postings).unwrap();
        }

        assert_eq!(
            query_ids(&index, 7),
            vec![CbdbGameId(0), CbdbGameId(1), CbdbGameId(2)]
        );
        index.compact(None, None).unwrap();

        assert_eq!(index.segment_count(), 1);
        assert_eq!(
            query_ids(&index, 7),
            vec![CbdbGameId(0), CbdbGameId(1), CbdbGameId(2)]
        );
        assert_eq!(
            query_ids(&index, 9),
            vec![CbdbGameId(0), CbdbGameId(1), CbdbGameId(2)]
        );

        let _ = fs::remove_dir_all(path);
    }

    #[test]
    fn mask_groups_roundtrip_multibyte_deltas() {
        let path = temp_path();
        let mut index = PositionIndex::open(&path, "mask", IndexKind::Mask).unwrap();

        let mut postings: Vec<MaskPosting> = [1u32, 127, 128, 12_345, u32::MAX - 7, u32::MAX]
            .iter()
            .map(|&id| MaskPosting {
                key: 5,
                game_id: CbdbGameId(id),
            })
            .collect();
        index.append_mask_segment(&mut postings).unwrap();

        assert_eq!(
            query_ids(&index, 5),
            vec![
                CbdbGameId(1),
                CbdbGameId(127),
                CbdbGameId(128),
                CbdbGameId(12_345),
                CbdbGameId(u32::MAX - 7),
                CbdbGameId(u32::MAX)
            ]
        );
        let _ = fs::remove_dir_all(path);
    }

    #[test]
    fn mask_merge_reencodes_groups_across_segments() {
        let path = temp_path();
        let mut index = PositionIndex::open(&path, "mask", IndexKind::Mask).unwrap();

        // Each segment holds ids that interleave with other segments' ranges;
        // the merged group must be re-encoded as one ascending sequence.
        let mut first: Vec<MaskPosting> = [10u32, 500, 9_000]
            .iter()
            .map(|&id| MaskPosting {
                key: 42,
                game_id: CbdbGameId(id),
            })
            .collect();
        index.append_mask_segment(&mut first).unwrap();
        let mut second: Vec<MaskPosting> = [11u32, 600]
            .iter()
            .map(|&id| MaskPosting {
                key: 42,
                game_id: CbdbGameId(id),
            })
            .collect();
        index.append_mask_segment(&mut second).unwrap();

        assert_eq!(index.segment_count(), 2);
        index.compact(None, None).unwrap();
        assert_eq!(index.segment_count(), 1);
        assert_eq!(
            query_ids(&index, 42),
            vec![
                CbdbGameId(10),
                CbdbGameId(11),
                CbdbGameId(500),
                CbdbGameId(600),
                CbdbGameId(9_000)
            ]
        );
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

#[cfg(test)]
mod segment_filter_tests {
    use super::{IndexKind, segment_filter};

    #[test]
    fn exact_bloom_admits_inserted_and_rejects_absent() {
        let dir = std::env::temp_dir().join(format!("cbdb_flt_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let keys: Vec<u64> = (0..1_000u64)
            .map(|i| i.wrapping_mul(0x9E37_79B9_7F4A_7C15))
            .collect();
        let bytes = segment_filter::build_exact(&keys);
        segment_filter::write(&dir, 0, &bytes).unwrap();

        for &key in &keys {
            assert!(segment_filter::allows(&dir, 0, IndexKind::Exact, key));
        }
        let mut false_positives = 0;
        for i in 1_000u64..3_000u64 {
            let key = i.wrapping_mul(0x9E37_79B9_7F4A_7C15);
            if segment_filter::allows(&dir, 0, IndexKind::Exact, key) {
                false_positives += 1;
            }
        }
        assert!(false_positives < 60, "FPR too high: {false_positives}/2000");

        // Missing filter file is permissive.
        assert!(segment_filter::allows(&dir, 99, IndexKind::Exact, keys[0]));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn mask_bitmap_has_zero_false_positives() {
        let dir = std::env::temp_dir().join(format!("cbdb_mbf_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let bytes = segment_filter::build_mask_bitmap(&[5, 300, 767]);
        segment_filter::write(&dir, 0, &bytes).unwrap();
        for key in 0..768u64 {
            let expected = key == 5 || key == 300 || key == 767;
            assert_eq!(
                segment_filter::allows(&dir, 0, IndexKind::Mask, key),
                expected,
                "key {key}"
            );
        }
        // Out-of-range keys are permissive (never valid anyway).
        assert!(segment_filter::allows(&dir, 0, IndexKind::Mask, 800));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
