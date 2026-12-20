use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use xxhash_rust::xxh3::{Xxh3, xxh3_64};

use crate::{Result, format, types::CbdbGameId};

mod exact;
pub(crate) use exact::move_code;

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

/// Exact segments use their own layout (see [`exact`]); only mask segments
/// keep flat index entries.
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

/// Read backend over an already-open segment file: mapped when the file is
/// large enough to benefit, buffered otherwise. Key lookups binary-search a
/// few bytes at scattered offsets; through a `BufReader` every seek refills
/// an 8 KiB buffer, through a map it touches one page.
fn backend_from_file(file: File, len: u64) -> DataBackend {
    // Safety: sealed segment files are immutable — new segments get new
    // ids and old ones are only deleted, never rewritten in place.
    if len >= 64 * 1024
        && let Ok(map) = unsafe { memmap2::Mmap::map(&file) }
    {
        return DataBackend::Mmap(MmapCursor {
            map: std::sync::Arc::new(map),
            pos: 0,
        });
    }
    DataBackend::Buffered(BufReader::new(file))
}

/// Per-segment key filters (`seg_NNNNN.flt`): mask segments carry a 768-bit
/// presence bitmap over piece-square keys (no false positives — there are
/// only 768 distinct keys). Exact segments need no filter: their bucket
/// directory answers a miss in one or two cache lines.
mod segment_filter {
    use super::*;

    pub(crate) fn path_for(dir: &Path, seg_id: SegmentId) -> PathBuf {
        dir.join(format!("seg_{seg_id:05}.flt"))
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

    /// Returns false when the mask bitmap proves the key cannot be present.
    /// Missing, unreadable or malformed filters are permissive.
    pub(crate) fn mask_allows(dir: &Path, seg_id: SegmentId, key: u64) -> bool {
        let Ok(bytes) = std::fs::read(path_for(dir, seg_id)) else {
            return true;
        };
        if bytes.len() < 99 || &bytes[0..3] != b"MB1" || key >= 768 {
            return true;
        }
        bytes[3 + (key / 8) as usize] & (1 << (key % 8)) != 0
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

/// One distinct `(position hash, game)` pair to index. Positions reached
/// more than once by the same game (repetitions, transpositions) collapse
/// to a single posting, carrying the move the game played from its first
/// occurrence of the position (see [`exact_postings`]).
pub(crate) struct ExactPosting {
    pub hash: u64,
    pub game_id: CbdbGameId,
    /// [`move_code`] of the next move, [`move_code::END`] when the game
    /// ends in the position.
    pub next: u16,
}

/// Appends one [`ExactPosting`] per distinct position of a game.
/// `hashes[ply]` is the position after `ply` moves (`hashes[0]` the
/// initial one) and `next(ply)` the [`move_code`] of the move played from
/// it, so `hashes` has one more element than the game has moves. A
/// position reached several times keeps the move from its first
/// occurrence, matching how replay-based consumers find it.
pub(crate) fn exact_postings(
    hashes: &[u64],
    next: impl Fn(usize) -> u16,
    game_id: CbdbGameId,
    out: &mut Vec<ExactPosting>,
) {
    let mut by_hash: Vec<(u64, usize)> = hashes.iter().copied().zip(0..).collect();
    // Ties on the hash sort by ply, so the first of each run is the first
    // occurrence.
    by_hash.sort_unstable();
    by_hash.dedup_by_key(|(hash, _)| *hash);
    let last_ply = hashes.len().saturating_sub(1);
    out.extend(by_hash.into_iter().map(|(hash, ply)| ExactPosting {
        hash,
        game_id,
        next: if ply < last_ply {
            next(ply)
        } else {
            move_code::END
        },
    }));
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

pub(crate) fn write_varint<W: Write + ?Sized>(w: &mut W, value: u32) -> Result<usize> {
    write_varint_u64(w, value as u64)
}

pub(crate) fn write_varint_u64<W: Write + ?Sized>(w: &mut W, mut value: u64) -> Result<usize> {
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

/// Like [`read_varint`] but also reports how many bytes the encoding
/// consumed, so extent-bounded readers can track their position.
pub(crate) fn read_varint_with_len<R: Read + ?Sized>(r: &mut R) -> Result<(u32, usize)> {
    let (value, len) = read_varint_u64_with_len(r)?;
    u32::try_from(value)
        .map(|value| (value, len))
        .map_err(|_| {
            crate::ChessBrowserError::DatabaseCorrupt(
                "index group contains a varint exceeding 32 bits".into(),
            )
        })
}

pub(crate) fn read_varint<R: Read + ?Sized>(r: &mut R) -> Result<u32> {
    read_varint_with_len(r).map(|(value, _)| value)
}

/// 64-bit varint used by the blocked exact `.idx` layout, whose key and
/// byte-offset deltas do not fit 32 bits.
pub(crate) fn read_varint_u64_with_len<R: Read + ?Sized>(r: &mut R) -> Result<(u64, usize)> {
    let mut value = 0u64;
    let mut shift = 0;
    let mut len = 0usize;
    loop {
        let mut byte = [0u8; 1];
        r.read_exact(&mut byte)?;
        len += 1;
        value |= ((byte[0] & 0x7f) as u64) << shift;
        if byte[0] & 0x80 == 0 {
            return Ok((value, len));
        }
        shift += 7;
        if shift >= 70 {
            return Err(crate::ChessBrowserError::DatabaseCorrupt(
                "index contains a truncated or oversized varint".into(),
            ));
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PositionPosting {
    pub game_id: CbdbGameId,
    /// Segment the posting was read from. Incremental maintenance uses
    /// this to apply per-generation tombstones; consumers should not
    /// depend on it.
    pub(crate) segment: SegmentId,
    /// [`move_code`] of the move the game played from its first occurrence
    /// of the position; [`move_code::UNKNOWN`] when the segment does not
    /// store it.
    pub(crate) next: u16,
}

/// The mapped exact segments of one manifest generation.
type ExactSnapshot = Arc<Vec<Arc<exact::Segment>>>;

pub struct PositionIndex {
    dir: PathBuf,
    segments: Vec<SegmentId>,
    kind: IndexKind,
    repaired: bool,
    /// Exact segments mapped on first query and kept for later ones.
    /// Cleared whenever `segments` changes, and before this process
    /// deletes segment files (Windows refuses to delete a mapped file).
    exact_maps: Mutex<Option<ExactSnapshot>>,
}

/// How a segment's on-disk payload version relates to the running build.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SegmentVersion {
    /// The layout this build reads and writes.
    Current,
    /// Older, legacy or unreadable: derived data, safe to drop and rebuild.
    Stale,
    /// Written by a newer build (component version or layout epoch): must
    /// never be dropped, so opening the index fails instead.
    Newer { found: u16 },
}

/// One mask idx entry: key plus where and how long its group is.
#[derive(Clone, Copy)]
struct SegmentEntry {
    key: u64,
    count: u32,
}

/// Sequential reader over a mask segment, for merges.
struct SegmentCursor {
    entries: BufReader<File>,
    dat: BufReader<File>,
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
        let open = |path: &Path| {
            File::open(path).map_err(|error| {
                if error.kind() == std::io::ErrorKind::NotFound {
                    crate::ChessBrowserError::DatabaseCorrupt(format!(
                        "Database index segment is missing: {}",
                        path.display()
                    ))
                } else {
                    crate::ChessBrowserError::Io(error)
                }
            })
        };
        let mut idx_file = open(idx_path)?;
        PositionIndex::check_header(&mut idx_file, "compact idx", kind)?;
        let idx_len = idx_file.metadata()?.len();
        let entry_count =
            (idx_len.saturating_sub(format::HEADER_SIZE as u64)) as usize / MASK_IDX_ENTRY_SIZE;
        if entry_count == 0 {
            return Ok(None);
        }

        let mut dat_file = open(dat_path)?;
        PositionIndex::check_header(&mut dat_file, "compact dat", kind)?;

        let mut cursor = Self {
            entries: BufReader::new(idx_file),
            dat: BufReader::new(dat_file),
            remaining_entries: entry_count,
            current: None,
            segment,
        };
        cursor.advance()?;
        Ok(Some(cursor))
    }

    /// Moves to the next entry and positions the data reader at its group.
    fn advance(&mut self) -> Result<()> {
        if self.remaining_entries == 0 {
            self.current = None;
            return Ok(());
        }
        // Flat entries: key u16 + offset u32 + count u32.
        let mut buf = [0u8; MASK_IDX_ENTRY_SIZE];
        self.entries.read_exact(&mut buf)?;
        self.remaining_entries -= 1;
        let key = u64::from(u16::from_le_bytes(buf[0..2].try_into().unwrap()));
        let offset = u64::from(u32::from_le_bytes(buf[2..6].try_into().unwrap()));
        let count = u32::from_le_bytes(buf[6..10].try_into().unwrap());
        self.dat.seek(SeekFrom::Start(offset))?;
        self.current = Some(SegmentEntry { key, count });
        Ok(())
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
        // Same guard as `open_existing`: never append to (or sweep) an
        // index a newer build wrote.
        for &id in &segments {
            if let SegmentVersion::Newer { found } = Self::segment_version(&dir, id, kind) {
                return Err(format::version_mismatch(kind.component(), found));
            }
        }
        Self::cleanup_orphaned_segments(&dir, &segments)?;

        Ok(Self {
            dir,
            segments,
            kind,
            repaired: false,
            exact_maps: Mutex::new(None),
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
        let mut repaired = segments.len() != manifest_segments.len();

        // Classify every segment before touching anything: one written by a
        // newer build fails the open and leaves the whole directory as it
        // is, because dropping it would silently destroy that build's index.
        let mut stale = false;
        for &id in &segments {
            match Self::segment_version(&dir, id, kind) {
                SegmentVersion::Current => {}
                SegmentVersion::Stale => stale = true,
                SegmentVersion::Newer { found } => {
                    return Err(format::version_mismatch(kind.component(), found));
                }
            }
        }

        // Payloads this build cannot decode because they predate it (e.g.
        // exact segments from before the deduplicated varint layout) are
        // dropped wholesale: the index is derived data, so marking it dirty
        // triggers a lazy rebuild instead of failing the open.
        let segments: Vec<SegmentId> = if stale {
            for &id in &segments {
                let _ = fs::remove_file(dir.join(format!("seg_{id:05}.idx")));
                let _ = fs::remove_file(dir.join(format!("seg_{id:05}.dat")));
                let _ = fs::remove_file(segment_filter::path_for(&dir, id));
            }
            let _ = fs::remove_file(Self::manifest_path(&dir));
            Vec::new()
        } else {
            segments
        };
        repaired |= stale;

        let index = Self {
            dir,
            segments,
            kind,
            repaired,
            exact_maps: Mutex::new(None),
        };
        if repaired {
            index.write_manifest(&index.segments)?;
        }
        Self::cleanup_orphaned_segments(&index.dir, &index.segments)?;
        Ok(index)
    }

    /// How a segment's payload version relates to this build, judged from
    /// the headers of both its `.idx` and `.dat` files. A newer file wins
    /// over a stale one: if either half was written by a newer build, the
    /// segment must be left alone.
    fn segment_version(dir: &Path, seg_id: SegmentId, kind: IndexKind) -> SegmentVersion {
        let supported = format::component_version::current(kind.component()).unwrap_or(0);
        let mut state = SegmentVersion::Current;
        for ext in ["idx", "dat"] {
            let path = dir.join(format!("seg_{seg_id:05}.{ext}"));
            let file_state = match File::open(&path).map(|mut file| format::peek_header(&mut file)) {
                Ok(Ok(format::RawHeader::Current(header))) => {
                    if header.component_id != kind.component() {
                        SegmentVersion::Stale
                    } else if header.component_version > supported {
                        SegmentVersion::Newer {
                            found: header.component_version,
                        }
                    } else if header.component_version < supported {
                        SegmentVersion::Stale
                    } else {
                        SegmentVersion::Current
                    }
                }
                // An unknown layout epoch can only come from a newer build.
                Ok(Err(crate::ChessBrowserError::IncompatibleVersion { found, .. })) => {
                    SegmentVersion::Newer { found }
                }
                // Legacy, unreadable or malformed: derived data, rebuildable.
                Ok(Ok(format::RawHeader::Legacy { .. })) | Ok(Err(_)) | Err(_) => {
                    SegmentVersion::Stale
                }
            };
            state = match (state, file_state) {
                (SegmentVersion::Newer { found }, _) | (_, SegmentVersion::Newer { found }) => {
                    SegmentVersion::Newer { found }
                }
                (SegmentVersion::Stale, _) | (_, SegmentVersion::Stale) => SegmentVersion::Stale,
                _ => SegmentVersion::Current,
            };
        }
        state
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
            // An entry this build cannot parse may name segments of a newer
            // layout. Skipping it would let the orphan sweep delete those
            // files, so the open fails instead and nothing is touched.
            let Some(id) = Self::parse_segment_name(trimmed) else {
                return Err(crate::ChessBrowserError::InvalidFormat(format!(
                    "{} has an entry this version does not understand ({trimmed:?}); \
                     the database may have been written by a newer version",
                    manifest_path.display()
                )));
            };
            segments.push(id);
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
                // Best effort: another process may still have an old
                // segment mapped (Windows refuses to delete it then); the
                // next open retries.
                if let Some(id) = Self::parse_segment_name(&stem_str)
                    && !live_set.contains(&id)
                {
                    let _ = fs::remove_file(&path);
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
        self.drop_exact_maps();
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
        self.drop_exact_maps();
        self.segments.push(seg_id);
        self.write_manifest(&self.segments)?;
        Ok(())
    }

    /// Forgets the mapped exact segments; the next query maps the current
    /// manifest's segments again.
    fn drop_exact_maps(&self) {
        *self.exact_maps.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    /// The mapped exact segments of the current manifest, mapping them on
    /// first use. Every query of one generation shares the same maps.
    fn exact_segments(&self) -> Result<ExactSnapshot> {
        debug_assert_eq!(self.kind, IndexKind::Exact);
        let mut guard = self.exact_maps.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(snapshot) = guard.as_ref() {
            return Ok(Arc::clone(snapshot));
        }
        let open_all = |ids: &[SegmentId]| -> Result<Vec<Arc<exact::Segment>>> {
            ids.iter()
                .map(|&id| {
                    exact::Segment::open(&self.segment_idx_path(id), &self.segment_dat_path(id), id)
                        .map(Arc::new)
                })
                .collect()
        };
        let segments = match open_all(&self.segments) {
            Ok(segments) => segments,
            // Another reader may have merged the index since this handle
            // read its manifest, deleting the segments it listed: serve the
            // current manifest instead.
            Err(error) => match Self::read_manifest(&self.dir) {
                Ok(ids) if ids != self.segments => open_all(&ids).map_err(|_| error)?,
                _ => return Err(error),
            },
        };
        let snapshot = Arc::new(segments);
        *guard = Some(Arc::clone(&snapshot));
        Ok(snapshot)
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

    /// Appends a segment for the exact-position index. Postings are sorted
    /// by `(hash, game_id)` and duplicate `(hash, game_id)` pairs are
    /// dropped (the first one's next move is kept). Keys reached by one
    /// game become singles, the rest posting groups; singles keep their
    /// next move so a later merge loses nothing.
    pub fn append_exact_segment(&mut self, postings: &mut [ExactPosting]) -> Result<SegmentId> {
        debug_assert_eq!(self.kind, IndexKind::Exact);
        postings.sort_unstable_by_key(|p| (p.hash, p.game_id.0));

        // Compact duplicates in place: the same (hash, game_id) can be
        // pushed more than once when callers replay a game twice (with the
        // same next move both times).
        let mut unique = 0usize;
        for i in 1..postings.len() {
            if postings[i].hash != postings[unique].hash
                || postings[i].game_id != postings[unique].game_id
            {
                unique += 1;
                postings.swap(unique, i);
            }
        }
        let postings = &postings[..if postings.is_empty() { 0 } else { unique + 1 }];

        let mut singles = 0u64;
        let mut max_game_id = 0u32;
        for (i, posting) in postings.iter().enumerate() {
            let alone = (i == 0 || postings[i - 1].hash != posting.hash)
                && postings.get(i + 1).is_none_or(|next| next.hash != posting.hash);
            singles += u64::from(alone);
            max_game_id = max_game_id.max(posting.game_id.0);
        }

        let seg_id = self.next_segment_id();
        let written = (|| {
            let mut writer = exact::SegmentWriter::create(
                &self.dir,
                seg_id,
                exact::SegmentPlan {
                    singles,
                    max_game_id,
                    single_codes: true,
                },
            )?;
            let mut group: Vec<(u32, u16)> = Vec::new();
            for run in postings.chunk_by(|a, b| a.hash == b.hash) {
                if let [only] = run {
                    writer.push_single(only.hash, only.game_id.0, only.next)?;
                } else {
                    group.clear();
                    group.extend(run.iter().map(|p| (p.game_id.0, p.next)));
                    writer.push_group(run[0].hash, &group)?;
                }
            }
            writer.finish()
        })();
        if let Err(error) = written {
            exact::remove_segment_files(&self.dir, seg_id);
            return Err(error);
        }
        self.finish_segment(seg_id)?;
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
                Self::push_mask_idx_entry(&mut idx_entries, key, group_offset, count);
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
        if self.kind == IndexKind::Exact {
            return Ok(());
        }
        let mut file = File::open(idx_path)?;
        match format::peek_header(&mut file)? {
            format::RawHeader::Current(_) => {}
            _ => return Ok(()),
        }
        let len = file.metadata()?.len();
        let mut reader = BufReader::new(file);
        let payload_len = len.saturating_sub(format::HEADER_SIZE as u64);
        if payload_len % MASK_IDX_ENTRY_SIZE as u64 != 0 {
            return Ok(());
        }
        let count = payload_len / MASK_IDX_ENTRY_SIZE as u64;
        reader.seek(SeekFrom::Start(format::HEADER_SIZE as u64))?;
        let mut keys = Vec::with_capacity(count as usize);
        let mut buf = [0u8; MASK_IDX_ENTRY_SIZE];
        for _ in 0..count {
            if reader.read_exact(&mut buf).is_err() {
                break;
            }
            keys.push(u16::from_le_bytes(buf[0..2].try_into().unwrap()) as u64);
        }
        let bytes = segment_filter::build_mask_bitmap(&keys);
        segment_filter::write(&self.dir, seg_id, &bytes)
    }

    /// Regenerates missing key filters for active segments. Filters are
    /// optional sidecars: queries treat a missing file as an unconditional
    /// pass, so backfilling is purely a performance repair and never affects
    /// results. Returns how many filters were written.
    pub fn backfill_filters(&self) -> Result<usize> {
        if self.kind == IndexKind::Exact {
            return Ok(0);
        }
        let mut written = 0usize;
        for &seg_id in &self.segments {
            if !segment_filter::path_for(&self.dir, seg_id).exists() {
                self.write_filter_from_idx(seg_id, &self.segment_idx_path(seg_id))?;
                written += 1;
            }
        }
        Ok(written)
    }

    /// Mask idx entry: key `u16` + offset `u32` + count `u32`.
    fn push_mask_idx_entry(buf: &mut Vec<u8>, key: u64, offset: u64, count: u32) {
        buf.extend_from_slice(&(key as u16).to_le_bytes());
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
        let result = match self.kind {
            IndexKind::Exact => {
                self.merge_exact_segments_to(seg_id, cancel, skip_game_ids, progress)
            }
            IndexKind::Mask => self.merge_segments_to(
                seg_id,
                &idx_path,
                &dat_path,
                cancel,
                skip_game_ids,
                progress,
            ),
        };
        if let Err(error) = result {
            exact::remove_segment_files(&self.dir, seg_id);
            return Err(error);
        }

        // Refresh the merged segment's key filter before publishing it.
        let _ = self.write_filter_from_idx(seg_id, &self.segment_idx_path(seg_id));

        // Publish the new manifest before deleting old segments. If interrupted
        // after this point, old files are harmless orphans; if interrupted
        // before it, the old manifest still points to complete segments.
        let old_segments = self.segments.clone();
        self.drop_exact_maps();
        self.segments.clear();
        self.segments.push(seg_id);
        self.write_manifest(&self.segments)?;

        for old_id in old_segments {
            let _ = fs::remove_file(self.segment_idx_path(old_id));
            let _ = fs::remove_file(self.segment_dat_path(old_id));
            let _ = fs::remove_file(segment_filter::path_for(&self.dir, old_id));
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
            .map(|cursor| cursor.remaining_entries as u64 + 1)
            .sum();
        let mut progress = MergeProgress::new(keys_total, progress);

        let mut dat = BufWriter::new(HashingWriter::new(File::create(dat_path)?));
        Self::write_header(dat.get_mut(), self.kind)?;
        let mut idx_entries = Vec::new();
        Self::merge_mask_cursors(
            cursors,
            &mut dat,
            &mut idx_entries,
            cancel,
            skip_game_ids,
            &mut progress,
        )?;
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

    /// K-way merge of every exact segment into the new segment `seg_id`.
    /// Each key's postings are gathered from the segments holding it,
    /// tombstoned ids dropped (`skip_game_ids`: game → first segment whose
    /// postings for it are valid), and written as a single or a group.
    /// Memory is bounded by the largest posting group (the start position's,
    /// about 8 bytes per game), not by the index size. The output keeps no
    /// single next moves; see [`exact`].
    fn merge_exact_segments_to(
        &self,
        seg_id: SegmentId,
        cancel: Option<&AtomicBool>,
        skip_game_ids: Option<&std::collections::HashMap<u32, u32>>,
        progress: Option<&mut dyn FnMut(u64, u64)>,
    ) -> Result<()> {
        use std::cmp::Reverse;
        use std::collections::BinaryHeap;

        let segments = self.exact_segments()?;
        let keys_total: u64 = segments
            .iter()
            .map(|segment| segment.single_count() + segment.multi_count())
            .sum();
        let mut progress = MergeProgress::new(keys_total, progress);

        // A merged single comes from an input single or from a group that
        // tombstones shrank to one game, so the inputs bound the count.
        let mut writer = exact::SegmentWriter::create(
            &self.dir,
            seg_id,
            exact::SegmentPlan {
                singles: keys_total,
                max_game_id: segments.iter().map(|s| s.max_game_id()).max().unwrap_or(0),
                single_codes: false,
            },
        )?;

        let mut cursors: Vec<exact::Cursor<'_>> = segments.iter().map(|s| s.cursor()).collect();
        let mut heads: Vec<Option<(u64, exact::Hit)>> = Vec::with_capacity(cursors.len());
        let mut heap = BinaryHeap::with_capacity(cursors.len());
        for (index, cursor) in cursors.iter_mut().enumerate() {
            let head = cursor.next_entry()?;
            if let Some((key, _)) = head {
                heap.push(Reverse((key, index)));
            }
            heads.push(head);
        }

        // (game id, code, segment id): the segment orders duplicate ids so
        // the newest segment's posting wins.
        let mut gathered: Vec<(u32, u16, SegmentId)> = Vec::new();
        let mut group: Vec<(u32, u16)> = Vec::new();
        let mut keys_done = 0u64;
        while let Some(Reverse((key, _))) = heap.peek().copied() {
            if keys_done.is_multiple_of(4096)
                && cancel.is_some_and(|flag| flag.load(Ordering::Relaxed))
            {
                return Err(crate::ChessBrowserError::Other("Operation cancelled".into()));
            }
            gathered.clear();
            while let Some(&Reverse((next_key, index))) = heap.peek() {
                if next_key != key {
                    break;
                }
                heap.pop();
                let segment = &segments[index];
                let keep = |id: u32| {
                    skip_game_ids.is_none_or(|skip| {
                        skip.get(&id).is_none_or(|&valid_from| segment.id() >= valid_from)
                    })
                };
                match heads[index].take().map(|(_, hit)| hit) {
                    Some(exact::Hit::Single { game_id, code }) => {
                        if keep(game_id) {
                            gathered.push((game_id, code, segment.id()));
                        }
                    }
                    Some(exact::Hit::Multi { offset }) => {
                        let mut reader = segment.group(offset)?;
                        while let Some((game_id, code)) = reader.next_posting()? {
                            if keep(game_id) {
                                gathered.push((game_id, code, segment.id()));
                            }
                        }
                    }
                    None => {}
                }
                progress.tick();
                keys_done += 1;
                let head = cursors[index].next_entry()?;
                if let Some((next, _)) = head {
                    heap.push(Reverse((next, index)));
                }
                heads[index] = head;
            }

            // Newest segment first among equal ids, then keep the first.
            gathered.sort_unstable_by_key(|&(id, _, segment)| (id, Reverse(segment)));
            gathered.dedup_by_key(|&mut (id, _, _)| id);
            match gathered.as_slice() {
                [] => {} // every posting was tombstoned: the key is gone
                &[(game_id, code, _)] => writer.push_single(key, game_id, code)?,
                _ => {
                    group.clear();
                    group.extend(gathered.iter().map(|&(id, code, _)| (id, code)));
                    writer.push_group(key, &group)?;
                }
            }
        }
        progress.finish();
        writer.finish()?;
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
            Self::push_mask_idx_entry(&mut entry, first, group_offset, ids.len() as u32);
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

    /// Exact-index lookup: streams every `(game, next move)` posting stored
    /// under `key`, segment by segment. Memory is bounded by the number of
    /// segments; group ids are decoded as the stream advances.
    pub fn query_streaming(&self, key: u64) -> Result<PostingStream> {
        let mut sources = Vec::new();
        for segment in self.exact_segments()?.iter() {
            match segment.lookup(key)? {
                None => {}
                Some(exact::Hit::Single { game_id, code }) => sources.push(PostingSource::Single(
                    PositionPosting {
                        game_id: CbdbGameId(game_id),
                        segment: segment.id(),
                        next: code,
                    },
                )),
                Some(exact::Hit::Multi { offset }) => {
                    sources.push(PostingSource::Group(segment.id(), segment.group(offset)?));
                }
            }
        }
        Ok(PostingStream {
            sources: sources.into_iter(),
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

    /// Searches a segment's `.idx` for `key` and, if present, returns a
    /// descriptor of the contiguous posting run in the segment's `.dat`.
    fn locate_key(&self, seg_id: SegmentId, key: u64) -> Result<Option<PostingRun>> {
        let idx_path = self.segment_idx_path(seg_id);
        let dat_path = self.segment_dat_path(seg_id);

        if !idx_path.exists() || !dat_path.exists() {
            return Ok(None);
        }

        // Cheap negative lookups: the presence bitmap proves absence
        // without touching the index at all.
        if !segment_filter::mask_allows(&self.dir, seg_id, key) {
            return Ok(None);
        }

        let mut idx_file = File::open(&idx_path)?;
        Self::check_header(&mut idx_file, "segment index", self.kind)?;

        let idx_len = idx_file.metadata()?.len();
        if idx_len == 0 {
            return Ok(None);
        }

        let entry_count = (idx_len as usize - format::HEADER_SIZE) / MASK_IDX_ENTRY_SIZE;
        let mut reader = backend_from_file(idx_file, idx_len);
        let header_offset = format::HEADER_SIZE as u64;
        let mut lo = 0;
        let mut hi = entry_count;
        let mut buf = [0u8; MASK_IDX_ENTRY_SIZE];

        while lo < hi {
            let mid = (lo + hi) / 2;
            let offset = header_offset + (mid * MASK_IDX_ENTRY_SIZE) as u64;
            reader.seek(SeekFrom::Start(offset))?;
            reader.read_exact(&mut buf)?;
            let mid_key = u16::from_le_bytes(buf[0..2].try_into().unwrap()) as u64;
            if mid_key < key {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }

        if lo >= entry_count {
            return Ok(None);
        }

        let entry_offset = header_offset + (lo * MASK_IDX_ENTRY_SIZE) as u64;
        reader.seek(SeekFrom::Start(entry_offset))?;
        reader.read_exact(&mut buf)?;

        let entry_key = u16::from_le_bytes(buf[0..2].try_into().unwrap()) as u64;
        if entry_key != key {
            return Ok(None);
        }

        let data_offset = u32::from_le_bytes(buf[2..6].try_into().unwrap()) as u64;
        let count = u32::from_le_bytes(buf[6..10].try_into().unwrap());

        Ok(Some(PostingRun {
            dat_path,
            data_offset,
            count,
            kind: self.kind,
            segment: seg_id,
        }))
    }
}

/// One mask posting run: `count` delta-varint ids at `data_offset` in the
/// segment's `.dat` file.
struct PostingRun {
    dat_path: PathBuf,
    data_offset: u64,
    count: u32,
    kind: IndexKind,
    segment: SegmentId,
}

/// Where an exact lookup's postings come from in one segment.
enum PostingSource {
    Single(PositionPosting),
    Group(SegmentId, exact::GroupReader),
}

/// Lazy iterator over the postings of one exact key across all segments.
/// Groups are decoded sequentially from the mapped `.dat`, so peak memory
/// does not grow with list size.
pub struct PostingStream {
    sources: std::vec::IntoIter<PostingSource>,
    current: Option<(SegmentId, exact::GroupReader)>,
}

impl Iterator for PostingStream {
    type Item = Result<PositionPosting>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            if let Some((segment, group)) = self.current.as_mut() {
                match group.next_posting() {
                    Ok(Some((game_id, next))) => {
                        return Some(Ok(PositionPosting {
                            game_id: CbdbGameId(game_id),
                            segment: *segment,
                            next,
                        }));
                    }
                    Ok(None) => self.current = None,
                    Err(error) => {
                        self.current = None;
                        return Some(Err(error));
                    }
                }
            }
            match self.sources.next()? {
                PostingSource::Single(posting) => return Some(Ok(posting)),
                PostingSource::Group(segment, group) => self.current = Some((segment, group)),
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
                let count = run.count;
                match open_run_backend(&run.dat_path, run.kind) {
                    Ok(dat) => {
                        self.current = Some(IdRunReader {
                            dat,
                            remaining: count,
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

    fn exact_query_ids(index: &PositionIndex, key: u64) -> Vec<CbdbGameId> {
        index
            .query_streaming(key)
            .unwrap()
            .map(|item| item.map(|posting| posting.game_id))
            .collect::<Result<Vec<_>>>()
            .unwrap()
    }

    fn query_ids(index: &PositionIndex, key: u64) -> Vec<CbdbGameId> {
        index
            .stream_ids(key)
            .unwrap()
            .map(|item| item.map(|(_, id)| CbdbGameId(id)))
            .collect::<Result<Vec<_>>>()
            .unwrap()
    }

    /// Rewrites one segment file's header as if a newer build wrote it.
    fn bump_segment_header(path: &Path, component_version: u16) {
        let mut bytes = fs::read(path).unwrap();
        let head: &[u8; format::HEADER_SIZE] = bytes[..format::HEADER_SIZE].try_into().unwrap();
        let mut header = format::Header::decode(head).unwrap();
        header.component_version = component_version;
        bytes[..format::HEADER_SIZE].copy_from_slice(&header.encode());
        fs::write(path, bytes).unwrap();
    }

    fn segment_files(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    fn exact_index_with_two_segments(path: &Path) {
        let mut index = PositionIndex::open(path, "positions", IndexKind::Exact).unwrap();
        for game in 0..2 {
            let mut postings = vec![ExactPosting {
                hash: 10,
                game_id: CbdbGameId(game),
                next: 0,
            }];
            index.append_exact_segment(&mut postings).unwrap();
        }
    }

    #[test]
    fn newer_segment_refuses_open_and_keeps_every_file() {
        let path = temp_path();
        exact_index_with_two_segments(&path);
        let dir = path.join("positions");
        let supported = format::component_version::current(format::component::EXACT_INDEX).unwrap();
        // Only the .dat half is newer: both halves must be checked.
        bump_segment_header(&dir.join("seg_00001.dat"), supported + 1);
        let before = segment_files(&dir);

        match PositionIndex::open_existing(&path, "positions", IndexKind::Exact) {
            Err(crate::ChessBrowserError::IncompatibleVersion { found, supported: s }) => {
                assert_eq!(found, supported + 1);
                assert_eq!(s, supported);
            }
            other => panic!("expected IncompatibleVersion, got {:?}", other.map(|_| ())),
        }
        assert_eq!(segment_files(&dir), before, "a newer index must be left untouched");

        let _ = fs::remove_dir_all(path);
    }

    #[test]
    fn older_segment_is_still_dropped_for_rebuild() {
        let path = temp_path();
        exact_index_with_two_segments(&path);
        let dir = path.join("positions");
        let supported = format::component_version::current(format::component::EXACT_INDEX).unwrap();
        bump_segment_header(&dir.join("seg_00000.idx"), supported - 1);

        let index = PositionIndex::open_existing(&path, "positions", IndexKind::Exact).unwrap();
        assert!(index.was_repaired());
        assert_eq!(index.segment_count(), 0);

        let _ = fs::remove_dir_all(path);
    }

    #[test]
    fn unparseable_manifest_entry_refuses_open_and_keeps_files() {
        let path = temp_path();
        exact_index_with_two_segments(&path);
        let dir = path.join("positions");
        let manifest = PositionIndex::manifest_path(&dir);
        let mut text = fs::read_to_string(&manifest).unwrap();
        text.push_str("run_00002 tier=2\n");
        fs::write(&manifest, &text).unwrap();
        let before = segment_files(&dir);

        assert!(matches!(
            PositionIndex::open_existing(&path, "positions", IndexKind::Exact),
            Err(crate::ChessBrowserError::InvalidFormat(_))
        ));
        assert_eq!(segment_files(&dir), before);
        assert_eq!(fs::read_to_string(&manifest).unwrap(), text);

        let _ = fs::remove_dir_all(path);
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
                    next: 0,
                },
                ExactPosting {
                    hash: 20,
                    game_id: CbdbGameId(segment),
                    next: 0,
                },
            ];
            index.append_exact_segment(&mut postings).unwrap();
        }

        let collect = |index: &PositionIndex, key: u64| -> Vec<u32> {
            index
                .query_streaming(key)
                .unwrap()
                .map(|item| item.map(|posting| posting.game_id.0))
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
    fn exact_groups_roundtrip_multibyte_deltas() {
        let path = temp_path();
        let mut index = PositionIndex::open(&path, "positions", IndexKind::Exact).unwrap();

        let mut postings: Vec<ExactPosting> = [1u32, 127, 128, 12_345, u32::MAX - 7, u32::MAX]
            .iter()
            .map(|&id| ExactPosting {
                hash: 5,
                game_id: CbdbGameId(id),
                next: 0,
            })
            .collect();
        index.append_exact_segment(&mut postings).unwrap();

        let ids = exact_query_ids(&index, 5);
        assert_eq!(
            ids,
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
    fn exact_append_dedupes_hash_game_pairs() {
        let path = temp_path();
        let mut index = PositionIndex::open(&path, "positions", IndexKind::Exact).unwrap();

        let mut postings = vec![
            ExactPosting {
                hash: 10,
                game_id: CbdbGameId(0),
                next: 0,
            },
            ExactPosting {
                hash: 10,
                game_id: CbdbGameId(0),
                next: 0,
            },
            ExactPosting {
                hash: 10,
                game_id: CbdbGameId(7),
                next: 0,
            },
            ExactPosting {
                hash: 10,
                game_id: CbdbGameId(7),
                next: 0,
            },
            ExactPosting {
                hash: 20,
                game_id: CbdbGameId(0),
                next: 0,
            },
        ];
        index.append_exact_segment(&mut postings).unwrap();

        assert_eq!(
            exact_query_ids(&index, 10),
            vec![CbdbGameId(0), CbdbGameId(7)]
        );
        assert_eq!(exact_query_ids(&index, 20), vec![CbdbGameId(0)]);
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
                next: 0,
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
                next: 0,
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
    fn open_existing_drops_stale_version_segments() {
        let path = temp_path();
        let mut index = PositionIndex::open(&path, "positions", IndexKind::Exact).unwrap();
        let mut postings = vec![ExactPosting {
            hash: 1,
            game_id: CbdbGameId(1),
            next: 0,
        }];
        index.append_exact_segment(&mut postings).unwrap();

        // Pretend the segment was written by the previous exact encoding:
        // downgrade its .idx component version to 1.
        let idx_path = path.join("positions/seg_00000.idx");
        let mut bytes = fs::read(&idx_path).unwrap();
        let version_pos = 8usize; // component_version field in the v4 header
        bytes[version_pos..version_pos + 2].copy_from_slice(&1u16.to_le_bytes());
        fs::write(&idx_path, &bytes).unwrap();

        let healed = PositionIndex::open_existing(&path, "positions", IndexKind::Exact).unwrap();
        assert!(healed.was_repaired());
        assert_eq!(healed.segment_count(), 0);
        assert!(!idx_path.exists());
        assert!(!path.join("positions/seg_00000.dat").exists());
        let manifest = fs::read_to_string(path.join("positions/manifest")).unwrap();
        assert!(!manifest.contains("seg_"));
        let _ = fs::remove_dir_all(path);
    }

    #[test]
    fn open_existing_removes_orphaned_segments() {
        let path = temp_path();
        let mut index = PositionIndex::open(&path, "positions", IndexKind::Exact).unwrap();
        let mut postings = vec![ExactPosting {
            hash: 1,
            game_id: CbdbGameId(1),
            next: 0,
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
}

#[cfg(test)]
mod segment_filter_tests {
    use super::segment_filter;

    #[test]
    fn short_mask_bitmap_is_permissive_not_a_panic() {
        let dir = std::env::temp_dir().join(format!("cbdb_mbs_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let bytes = segment_filter::build_mask_bitmap(&[5]);
        segment_filter::write(&dir, 0, &bytes[..97]).unwrap();
        assert!(segment_filter::mask_allows(&dir, 0, 767));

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
                segment_filter::mask_allows(&dir, 0, key),
                expected,
                "key {key}"
            );
        }
        // Out-of-range keys are permissive (never valid anyway).
        assert!(segment_filter::mask_allows(&dir, 0, 800));

        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod exact_snapshot_tests {
    use super::*;

    fn posting(hash: u64, game: u32) -> ExactPosting {
        ExactPosting {
            hash,
            game_id: CbdbGameId(game),
            next: move_code::from_uci("e2e4"),
        }
    }

    fn ids(index: &PositionIndex, key: u64) -> Vec<u32> {
        let mut out: Vec<u32> = index
            .query_streaming(key)
            .unwrap()
            .map(|p| p.unwrap().game_id.0)
            .collect();
        out.sort_unstable();
        out
    }

    #[test]
    fn handle_follows_a_compaction_done_by_another_handle() {
        let path = std::env::temp_dir().join(format!("cbdb_snapshot_{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        let mut writer = PositionIndex::open(&path, "positions", IndexKind::Exact).unwrap();
        writer.append_exact_segment(&mut [posting(7, 1), posting(9, 1)]).unwrap();
        writer.append_exact_segment(&mut [posting(7, 2)]).unwrap();

        // A second handle reads the manifest, then the first merges and
        // deletes the segments it listed before it queries anything.
        let reader = PositionIndex::open_existing(&path, "positions", IndexKind::Exact).unwrap();
        assert!(writer.compact(None, None).unwrap());
        assert_eq!(ids(&reader, 7), vec![1, 2]);
        assert_eq!(ids(&reader, 9), vec![1]);
        assert_eq!(ids(&writer, 7), vec![1, 2]);
        // Compaction kept the group's codes; the single lost its own.
        let codes: Vec<u16> = writer.query_streaming(9).unwrap().map(|p| p.unwrap().next).collect();
        assert_eq!(codes, vec![move_code::UNKNOWN]);
        let codes: Vec<u16> = writer.query_streaming(7).unwrap().map(|p| p.unwrap().next).collect();
        assert_eq!(codes, vec![move_code::from_uci("e2e4"); 2]);
        let _ = fs::remove_dir_all(&path);
    }
}
