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

/// Exact v2 `.idx` payloads are blocked and front-coded (see
/// [`exact_idx`]); groups are extent-delimited, so no flat entry layout
/// remains for the exact index.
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

    /// Builds a bloom filter over `keys` (10 bits/key, k=4 → ≈1.2% FPR).
    /// A false positive only costs one failed `.idx` binary search, so the
    /// filter trades a slightly higher FPR than the old 12-bit layout for
    /// ~17% fewer bytes; `m` is used directly (no power-of-two rounding —
    /// the bitmap indexes `hash % m`, which works for any width).
    pub(crate) fn build_exact(keys: &[u64]) -> Vec<u8> {
        let n = keys.len().max(1);
        let m_bits = (n as u64 * 10).max(1024);
        // m need not be a power of two; the bitmap just rounds up to whole
        // bytes (bit indexes are taken modulo m_bits, so every index stays
        // inside the buffer).
        let m_bytes = m_bits.div_ceil(8) as usize;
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
    ///
    /// Exact filters are memory-mapped rather than read: a probe touches
    /// only its `k` bit positions, while the file holds 10 bits per key of
    /// the whole segment (hundreds of MB on a compacted multi-million-game
    /// index). The mapping lives for this one probe, so no handle outlives
    /// the query.
    pub(crate) fn allows(dir: &Path, seg_id: SegmentId, kind: IndexKind, key: u64) -> bool {
        let path = path_for(dir, seg_id);
        match kind {
            IndexKind::Exact => {
                let Ok(file) = File::open(&path) else {
                    return true;
                };
                // Safety: segment filters are immutable once written (they
                // are replaced by atomic rename, never rewritten in place),
                // so the mapped bytes cannot change under the probe.
                match unsafe { memmap2::Mmap::map(&file) } {
                    Ok(map) => exact_allows(&map, key),
                    Err(_) => true,
                }
            }
            IndexKind::Mask => {
                let Ok(bytes) = std::fs::read(&path) else {
                    return true;
                };
                if bytes.len() < 99 || &bytes[0..3] != b"MB1" || key >= 768 {
                    return true;
                }
                bytes[3 + (key / 8) as usize] & (1 << (key % 8)) != 0
            }
        }
    }

    /// Bloom probe over the bytes of a `BF1` filter. Malformed filters
    /// (truncated, zero-width, or claiming more bits than they hold) are
    /// permissive rather than a panic or a false negative.
    pub(crate) fn exact_allows(bytes: &[u8], key: u64) -> bool {
        if bytes.len() < 11 || &bytes[0..3] != b"BF1" {
            return true;
        }
        let m_bits = u32::from_le_bytes(bytes[3..7].try_into().unwrap()) as u64;
        let k = bytes[7] as u64;
        if m_bits == 0 || 11 + m_bits.div_ceil(8) > bytes.len() as u64 {
            return true;
        }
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

    pub(crate) fn write(dir: &Path, seg_id: SegmentId, bytes: &[u8]) -> Result<()> {
        crate::storage::atomic_write(&path_for(dir, seg_id), bytes)?;
        Ok(())
    }
}

/// Blocked, front-coded `.idx` payload for exact segments (component
/// version 2). Sorted `(key, group offset)` pairs are grouped into blocks
/// of [`EXACT_IDX_BLOCK_STRIDE`] entries, each entry stored as a
/// delta-varint pair relative to its predecessor. Blocks are followed by a
/// fence table (one entry per block: its first key, its first group's
/// `.dat` offset and the block's own byte offset) and a fixed footer, so
/// lookups binary-search the small fence table and then linearly decode a
/// single block. Payload layout:
///
/// ```text
/// [block 0] [block 1] ... [block n-1]
/// [fence 0] ... [fence n-1]     16 B each
/// [footer]                      12 B: stride, fence count, entry total
/// ```
mod exact_idx {
    use super::*;

    pub(crate) const BLOCK_STRIDE: u32 = 128;
    pub(crate) const FENCE_SIZE: usize = 16; // base key u64 + group offset u32 + block offset u32
    pub(crate) const FOOTER_SIZE: usize = 12; // stride u32 + fence count u32 + entry total u32

    /// Parsed footer of a blocked `.idx` payload.
    #[derive(Clone, Copy)]
    pub(crate) struct Footer {
        pub fence_count: u32,
        pub total_entries: u32,
    }

    /// Reads and validates the footer at the end of an `.idx` payload of
    /// `idx_len` bytes (header included). Returns `None` for an empty
    /// index.
    pub(crate) fn read_footer<R: Read + Seek>(
        reader: &mut R,
        idx_len: u64,
    ) -> Result<Option<Footer>> {
        let payload_len = idx_len - format::HEADER_SIZE as u64;
        if payload_len < FOOTER_SIZE as u64 {
            return Ok(None);
        }
        reader.seek(SeekFrom::Start(idx_len - FOOTER_SIZE as u64))?;
        let mut buf = [0u8; FOOTER_SIZE];
        reader.read_exact(&mut buf)?;
        let stride = u32::from_le_bytes(buf[0..4].try_into().unwrap());
        let fence_count = u32::from_le_bytes(buf[4..8].try_into().unwrap());
        let total_entries = u32::from_le_bytes(buf[8..12].try_into().unwrap());
        if stride != BLOCK_STRIDE {
            return Err(crate::ChessBrowserError::DatabaseCorrupt(format!(
                "exact index uses unsupported block stride {stride}"
            )));
        }
        if fence_count == 0 {
            return Ok(None);
        }
        let expected_blocks = total_entries.div_ceil(BLOCK_STRIDE);
        if fence_count != expected_blocks {
            return Err(crate::ChessBrowserError::DatabaseCorrupt(
                "exact index fence count does not match its entry total".into(),
            ));
        }
        Ok(Some(Footer {
            fence_count,
            total_entries,
        }))
    }

    /// Byte offset where the fence table starts (absolute in the file).
    pub(crate) fn fence_table_start(idx_len: u64, fence_count: u32) -> u64 {
        idx_len - FOOTER_SIZE as u64 - fence_count as u64 * FENCE_SIZE as u64
    }

    /// Reads one fence record: `(base key, first group's .dat offset,
    /// block's byte offset in the payload)`.
    pub(crate) fn read_fence<R: Read + Seek>(
        reader: &mut R,
        fence_table_start: u64,
        index: u32,
    ) -> Result<(u64, u64, u64)> {
        reader.seek(SeekFrom::Start(
            fence_table_start + index as u64 * FENCE_SIZE as u64,
        ))?;
        let mut buf = [0u8; FENCE_SIZE];
        reader.read_exact(&mut buf)?;
        Ok((
            u64::from_le_bytes(buf[0..8].try_into().unwrap()),
            u32::from_le_bytes(buf[8..12].try_into().unwrap()) as u64,
            u32::from_le_bytes(buf[12..16].try_into().unwrap()) as u64,
        ))
    }

    /// Incremental builder producing the full `.idx` payload bytes. Keys
    /// must be pushed in ascending order with non-decreasing group offsets.
    pub(crate) struct Builder {
        blocks: Vec<u8>,
        block: Vec<u8>,
        block_entries: u32,
        prev_key: u64,
        prev_offset: u64,
        fences: Vec<(u64, u32, u32)>,
        total: u32,
    }

    impl Builder {
        pub(crate) fn new() -> Self {
            Self {
                blocks: Vec::new(),
                block: Vec::new(),
                block_entries: 0,
                prev_key: 0,
                prev_offset: 0,
                fences: Vec::new(),
                total: 0,
            }
        }

        pub(crate) fn push(&mut self, key: u64, offset: u64) {
            if self.block_entries == 0 {
                self.fences
                    .push((key, offset as u32, self.blocks.len() as u32));
                self.prev_key = key;
                self.prev_offset = offset;
            }
            // Writes into a Vec cannot fail; varint encoding of ascending
            // deltas is well-defined for wrapping subtraction.
            let _ = write_varint_u64(&mut self.block, key.wrapping_sub(self.prev_key));
            let _ = write_varint_u64(&mut self.block, offset.wrapping_sub(self.prev_offset));
            self.prev_key = key;
            self.prev_offset = offset;
            self.block_entries += 1;
            self.total += 1;
            if self.block_entries == BLOCK_STRIDE {
                self.flush_block();
            }
        }

        fn flush_block(&mut self) {
            self.blocks.append(&mut self.block);
            self.block_entries = 0;
        }

        pub(crate) fn finish(mut self) -> Vec<u8> {
            if self.block_entries > 0 {
                self.flush_block();
            }
            let mut out = std::mem::take(&mut self.blocks);
            for &(base_key, group_offset, block_offset) in &self.fences {
                out.extend_from_slice(&base_key.to_le_bytes());
                out.extend_from_slice(&group_offset.to_le_bytes());
                out.extend_from_slice(&block_offset.to_le_bytes());
            }
            out.extend_from_slice(&BLOCK_STRIDE.to_le_bytes());
            out.extend_from_slice(&(self.fences.len() as u32).to_le_bytes());
            out.extend_from_slice(&self.total.to_le_bytes());
            out
        }
    }

    /// Locates `key` in a blocked `.idx` payload of `idx_len` bytes.
    /// Returns the group's `.dat` offset plus the offset where the group
    /// ends (`None` for the final entry, whose extent runs to the `.dat`
    /// EOF).
    pub(crate) fn locate<R: Read + Seek>(
        reader: &mut R,
        idx_len: u64,
        key: u64,
    ) -> Result<Option<(u64, Option<u64>)>> {
        let Some(footer) = read_footer(reader, idx_len)? else {
            return Ok(None);
        };
        let fence_table_start = fence_table_start(idx_len, footer.fence_count);

        // Binary search the fences for the last block whose base key is
        // <= the target.
        let mut lo = 0u32;
        let mut hi = footer.fence_count;
        while lo < hi {
            let mid = (lo + hi) / 2;
            let (base_key, _, _) = read_fence(reader, fence_table_start, mid)?;
            if base_key <= key {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        if lo == 0 {
            return Ok(None); // key is below every block's base key
        }
        let block = lo - 1;
        let (base_key, base_offset, block_offset) =
            read_fence(reader, fence_table_start, block)?;
        let block_end = if block + 1 < footer.fence_count {
            read_fence(reader, fence_table_start, block + 1)?.2
        } else {
            // The last block ends where the fence table begins (the fence
            // offsets are payload-relative, the table position is absolute).
            fence_table_start - format::HEADER_SIZE as u64
        };

        // Decode the block, accumulating key and offset deltas, until the
        // key is matched, passed, or the block ends. Block offsets are
        // payload-relative; seeks are absolute in the file. Reading from
        // the byte slice consumes it, so no manual cursor bumps are needed.
        reader.seek(SeekFrom::Start(format::HEADER_SIZE as u64 + block_offset))?;
        let span = (block_end - block_offset) as usize;
        let mut buf = vec![0u8; span];
        reader.read_exact(&mut buf)?;
        let mut slice: &[u8] = &buf;
        let mut acc_key = base_key;
        let mut acc_offset = base_offset;
        while !slice.is_empty() {
            let (key_delta, _) = read_varint_u64_with_len(&mut slice)?;
            let (offset_delta, _) = read_varint_u64_with_len(&mut slice)?;
            acc_key = acc_key.wrapping_add(key_delta);
            acc_offset = acc_offset.wrapping_add(offset_delta);
            if acc_key == key {
                // The group ends where the next entry's offset begins: the
                // following entry in this block, the next block's first
                // group (fence), or — for the very last entry — the `.dat`
                // EOF.
                let next = if !slice.is_empty() {
                    let (_, _) = read_varint_u64_with_len(&mut slice)?;
                    let (offset_delta, _) = read_varint_u64_with_len(&mut slice)?;
                    Some(acc_offset.wrapping_add(offset_delta))
                } else if block + 1 < footer.fence_count {
                    Some(read_fence(reader, fence_table_start, block + 1)?.1)
                } else {
                    None
                };
                return Ok(Some((acc_offset, next)));
            }
            if acc_key > key {
                break;
            }
        }
        Ok(None)
    }

    /// Sequential decoder over every `(key, group offset)` pair of a
    /// blocked `.idx` payload, in key order. Used by segment merges and
    /// filter backfill.
    pub(crate) struct Decoder<R: Read + Seek> {
        inner: R,
        footer: Footer,
        fence_table_start: u64,
        next_fence: u32,
        /// Current block bytes and decode position.
        block: Vec<u8>,
        block_pos: usize,
        block_entries_left: u32,
        base_key: u64,
        base_offset: u64,
        acc_key: u64,
        acc_offset: u64,
        total_left: u32,
    }

    impl<R: Read + Seek> Decoder<R> {
        pub(crate) fn new(mut inner: R, idx_len: u64) -> Result<Option<Self>> {
            let Some(footer) = read_footer(&mut inner, idx_len)? else {
                return Ok(None);
            };
            let fence_table_start = fence_table_start(idx_len, footer.fence_count);
            let mut decoder = Self {
                inner,
                footer,
                fence_table_start,
                next_fence: 0,
                block: Vec::new(),
                block_pos: 0,
                block_entries_left: 0,
                base_key: 0,
                base_offset: 0,
                acc_key: 0,
                acc_offset: 0,
                total_left: footer.total_entries,
            };
            decoder.load_next_block()?;
            Ok(Some(decoder))
        }

        /// Total `(key, offset)` pairs in the payload (from the footer).
        pub(crate) fn total_entries(&self) -> u32 {
            self.footer.total_entries
        }

        fn load_next_block(&mut self) -> Result<()> {
            let (base_key, base_offset, block_offset) =
                read_fence(&mut self.inner, self.fence_table_start, self.next_fence)?;
            let block_end = if self.next_fence + 1 < self.footer.fence_count {
                read_fence(&mut self.inner, self.fence_table_start, self.next_fence + 1)?.2
            } else {
                // Payload-relative end of the final block (see `locate`).
                self.fence_table_start - format::HEADER_SIZE as u64
            };
            self.inner
                .seek(SeekFrom::Start(format::HEADER_SIZE as u64 + block_offset))?;
            let span = (block_end - block_offset) as usize;
            self.block = vec![0u8; span];
            self.inner.read_exact(&mut self.block)?;
            self.block_pos = 0;
            self.block_entries_left = BLOCK_STRIDE.min(self.total_left);
            self.base_key = base_key;
            self.base_offset = base_offset;
            self.acc_key = base_key;
            self.acc_offset = base_offset;
            self.next_fence += 1;
            Ok(())
        }

        /// Yields the next `(key, group offset)` pair, or `None` at the end.
        pub(crate) fn next_entry(&mut self) -> Result<Option<(u64, u64)>> {
            if self.total_left == 0 {
                return Ok(None);
            }
            if self.block_entries_left == 0 {
                self.load_next_block()?;
            }
            let mut slice: &[u8] = &self.block[self.block_pos..];
            let (key_delta, len) = read_varint_u64_with_len(&mut slice)?;
            let (offset_delta, len2) = read_varint_u64_with_len(&mut slice)?;
            self.block_pos += len + len2;
            self.block_entries_left -= 1;
            self.total_left -= 1;
            self.acc_key = self.acc_key.wrapping_add(key_delta);
            self.acc_offset = self.acc_offset.wrapping_add(offset_delta);
            Ok(Some((self.acc_key, self.acc_offset)))
        }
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
/// to a single posting; consumers that need a ply replay the game to its
/// first occurrence of the hash.
pub(crate) struct ExactPosting {
    pub hash: u64,
    pub game_id: CbdbGameId,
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
}

pub struct PositionIndex {
    dir: PathBuf,
    segments: Vec<SegmentId>,
    kind: IndexKind,
    repaired: bool,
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

/// Where a segment cursor reads its `(key, group offset)` idx entries
/// from: the blocked front-coded payload for exact segments, flat
/// fixed-size entries for mask segments.
enum EntrySource {
    Exact(exact_idx::Decoder<BufReader<File>>),
    Flat(BufReader<File>),
}

/// One resolved idx entry: key plus where its group lives in the `.dat`.
/// The group's byte extent ends where the next entry's offset begins (at
/// the `.dat` EOF for the final group), so exact entries need no count;
/// `count` is the mask-only id tally (zero for exact).
#[derive(Clone, Copy)]
struct SegmentEntry {
    key: u64,
    extent: u64,
    count: u32,
}

struct SegmentCursor {
    entries: EntrySource,
    dat: BufReader<File>,
    dat_len: u64,
    remaining_entries: usize,
    current: Option<SegmentEntry>,
    /// Peeked next idx entry `(key, offset, count)`, held so the current
    /// group's extent can end exactly where the next group begins.
    pending: Option<(u64, u64, u32)>,
    segment: SegmentId,
}

impl SegmentCursor {
    fn open(
        idx_path: &Path,
        dat_path: &Path,
        kind: IndexKind,
        segment: SegmentId,
    ) -> Result<Option<Self>> {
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

        let (entries, entry_count) = match kind {
            IndexKind::Exact => {
                let Some(decoder) = exact_idx::Decoder::new(BufReader::new(idx_file), idx_len)?
                else {
                    return Ok(None);
                };
                let total = decoder.total_entries() as usize;
                (EntrySource::Exact(decoder), total)
            }
            IndexKind::Mask => {
                let entry_count =
                    (idx_len as usize - format::HEADER_SIZE) / MASK_IDX_ENTRY_SIZE;
                if entry_count == 0 {
                    return Ok(None);
                }
                (
                    EntrySource::Flat(BufReader::new(idx_file)),
                    entry_count,
                )
            }
        };

        let mut dat_file = File::open(dat_path).map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                crate::ChessBrowserError::DatabaseCorrupt(format!(
                    "Database index segment is missing: {}",
                    dat_path.display()
                ))
            } else {
                crate::ChessBrowserError::Io(error)
            }
        })?;
        PositionIndex::check_header(&mut dat_file, "compact dat", kind)?;
        let dat_len = dat_file.metadata()?.len();

        let mut cursor = Self {
            entries,
            dat: BufReader::new(dat_file),
            dat_len,
            remaining_entries: entry_count,
            current: None,
            pending: None,
            segment,
        };
        cursor.pending = cursor.read_entry()?;
        cursor.advance()?;
        Ok(Some(cursor))
    }

    fn read_entry(&mut self) -> Result<Option<(u64, u64, u32)>> {
        if self.remaining_entries == 0 {
            return Ok(None);
        }
        let entry = match &mut self.entries {
            EntrySource::Exact(decoder) => decoder
                .next_entry()?
                .map(|(key, offset)| (key, offset, 0u32)),
            // Flat entries are the mask layout: key u16 + offset u32 + count u32.
            EntrySource::Flat(idx) => {
                let mut buf = [0u8; MASK_IDX_ENTRY_SIZE];
                idx.read_exact(&mut buf)?;
                Some((
                    u16::from_le_bytes(buf[0..2].try_into().unwrap()) as u64,
                    u32::from_le_bytes(buf[2..6].try_into().unwrap()) as u64,
                    u32::from_le_bytes(buf[6..10].try_into().unwrap()),
                ))
            }
        };
        if entry.is_some() {
            self.remaining_entries -= 1;
        }
        Ok(entry)
    }

    fn advance(&mut self) -> Result<()> {
        let Some((key, offset, count)) = self.pending.take() else {
            self.current = None;
            return Ok(());
        };
        self.pending = self.read_entry()?;
        let extent = match self.pending {
            Some((_, next_offset, _)) => next_offset - offset,
            None => self.dat_len.saturating_sub(offset),
        };
        self.dat.seek(SeekFrom::Start(offset))?;
        self.current = Some(SegmentEntry { key, extent, count });
        Ok(())
    }

    /// Decodes the current exact group and re-encodes it into `out` as a
    /// continuation of the merged output group: deltas run relative to the
    /// ids already written (`prev_out`), because each segment encodes its
    /// group against its own first id. Optionally drops ids shadowed by a
    /// tombstone generation (`valid_from` newer than this cursor's own
    /// segment). Returns the bytes written.
    fn copy_exact_group_merged(
        &mut self,
        out: &mut impl Write,
        prev_out: &mut Option<u32>,
        skip: Option<&std::collections::HashMap<u32, u32>>,
    ) -> Result<u64> {
        let extent = self.current.expect("cursor has a current group").extent;
        let mut consumed = 0u64;
        let mut written = 0u64;
        let mut prev_in: Option<u32> = None;
        while consumed < extent {
            let (delta, len) = read_varint_with_len(&mut self.dat)?;
            consumed += len as u64;
            if consumed > extent {
                return Err(crate::ChessBrowserError::DatabaseCorrupt(
                    "exact index group overruns its recorded extent".into(),
                ));
            }
            let id = prev_in.map_or(delta, |p| p.wrapping_add(delta));
            prev_in = Some(id);
            if skip.is_some_and(|map| {
                map.get(&id)
                    .is_some_and(|&valid_from| self.segment < valid_from)
            }) {
                continue;
            }
            written += match *prev_out {
                None => write_varint(out, id)?,
                Some(p) => write_varint(out, id - p)?,
            } as u64;
            *prev_out = Some(id);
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

    /// Appends a segment for the exact-position index. Postings are sorted
    /// by `(hash, game_id)` and duplicate `(hash, game_id)` pairs are
    /// dropped; each hash group is stored as ascending delta-varint game
    /// ids (no ply — consumers replay to the first occurrence).
    pub fn append_exact_segment(&mut self, postings: &mut [ExactPosting]) -> Result<SegmentId> {
        postings.sort_unstable_by_key(|p| (p.hash, p.game_id.0));

        // Compact duplicates in place: the same (hash, game_id) can be
        // pushed more than once when callers replay a game's positions
        // without deduplicating.
        let mut unique = 0usize;
        for i in 1..postings.len() {
            if postings[i].hash != postings[unique].hash
                || postings[i].game_id != postings[unique].game_id
            {
                unique += 1;
                postings.swap(unique, i);
            }
        }
        let n = if postings.is_empty() { 0 } else { unique + 1 };

        let seg_id = self.next_segment_id();
        self.write_segment(seg_id, |dat| {
            let mut idx = exact_idx::Builder::new();
            let mut offset: u64 = format::HEADER_SIZE as u64;
            let mut i = 0;

            while i < n {
                let key = postings[i].hash;
                let group_offset = offset;
                let mut prev: Option<u32> = None;
                while i < n && postings[i].hash == key {
                    let id = postings[i].game_id.0;
                    offset += match prev {
                        None => write_varint(dat, id)?,
                        Some(p) => write_varint(dat, id - p)?,
                    } as u64;
                    prev = Some(id);
                    i += 1;
                }
                if offset > u32::MAX as u64 {
                    return Err(crate::ChessBrowserError::Other(
                        "exact index segment exceeds the 4 GiB offset limit; \
                         compact into smaller segments"
                            .into(),
                    ));
                }
                idx.push(key, group_offset);
            }

            Ok(idx.finish())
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
        let mut file = File::open(idx_path)?;
        match format::peek_header(&mut file)? {
            format::RawHeader::Current(_) => {}
            _ => return Ok(()),
        }
        let len = file.metadata()?.len();
        let mut reader = BufReader::new(file);
        let keys: Vec<u64> = match self.kind {
            IndexKind::Exact => {
                let mut keys = Vec::new();
                if let Some(mut decoder) = exact_idx::Decoder::new(reader, len)? {
                    while let Some((key, _)) = decoder.next_entry()? {
                        keys.push(key);
                    }
                }
                keys
            }
            IndexKind::Mask => {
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
                keys
            }
        };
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
        let idx_entries = match self.kind {
            IndexKind::Exact => {
                let mut builder = exact_idx::Builder::new();
                Self::merge_exact_cursors(
                    cursors,
                    &mut dat,
                    &mut builder,
                    cancel,
                    skip_game_ids,
                    &mut progress,
                )?;
                builder.finish()
            }
            IndexKind::Mask => {
                let mut entries = Vec::new();
                Self::merge_mask_cursors(
                    cursors,
                    &mut dat,
                    &mut entries,
                    cancel,
                    skip_game_ids,
                    &mut progress,
                )?;
                entries
            }
        };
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

    /// K-way merge for exact segments. Each segment encodes its group
    /// against its own first id, so contributions are decoded and
    /// re-encoded as one ascending delta-varint run per key (dropping
    /// tombstoned ids when requested). Memory is bounded by the segment
    /// count; the ids stream through one varint at a time.
    fn merge_exact_cursors(
        mut cursors: Vec<SegmentCursor>,
        dat: &mut BufWriter<HashingWriter<File>>,
        idx: &mut exact_idx::Builder,
        cancel: Option<&AtomicBool>,
        skip_game_ids: Option<&std::collections::HashMap<u32, u32>>,
        progress: &mut MergeProgress,
    ) -> Result<()> {
        let mut output_offset = format::HEADER_SIZE as u64;

        while let Some(first) = Self::min_cursor_key(&cursors) {
            if cancel.is_some_and(|flag| flag.load(Ordering::Relaxed)) {
                return Err(crate::ChessBrowserError::Other(
                    "Operation cancelled".into(),
                ));
            }
            let group_offset = output_offset;
            // Each output group restarts its delta run: the first id is
            // encoded absolute.
            let mut prev_out: Option<u32> = None;

            for cursor in &mut cursors {
                if cursor.current.is_none_or(|entry| entry.key != first) {
                    continue;
                }
                let written = cursor.copy_exact_group_merged(dat, &mut prev_out, skip_game_ids)?;
                output_offset += written;
                cursor.advance()?;
            }
            progress.tick();

            if output_offset > u32::MAX as u64 {
                return Err(crate::ChessBrowserError::Other(
                    "exact index segment exceeds the 4 GiB offset limit; \
                     compact into smaller segments"
                        .into(),
                ));
            }
            // Every id may have been tombstoned away: an empty group is
            // simply omitted so the key is reported absent.
            if output_offset > group_offset {
                idx.push(first, group_offset);
            }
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

    /// Exact-index lookup: streams the deduplicated game ids stored under
    /// `hash`. Memory is bounded by the number of segments (one small run
    /// descriptor each), never by the size of the id list itself.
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

    /// Searches a segment's `.idx` for `key` and, if present, returns a
    /// descriptor of the contiguous posting run in the segment's `.dat`.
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

        let mut idx_file = File::open(&idx_path)?;
        Self::check_header(&mut idx_file, "segment index", self.kind)?;

        let idx_len = idx_file.metadata()?.len();
        if idx_len == 0 {
            return Ok(None);
        }

        match self.kind {
            IndexKind::Exact => {
                // Blocked, front-coded layout: binary-search the fence
                // table, then decode one block.
                let mut reader = backend_from_file(idx_file, idx_len);
                let Some((data_offset, next_offset)) =
                    exact_idx::locate(&mut reader, idx_len, key)?
                else {
                    return Ok(None);
                };
                let bound = RunBound::Extent(match next_offset {
                    Some(end) => end,
                    None => fs::metadata(&dat_path)?.len(),
                });
                Ok(Some(PostingRun {
                    dat_path,
                    data_offset,
                    bound,
                    kind: self.kind,
                    segment: seg_id,
                }))
            }
            IndexKind::Mask => {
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
                    bound: RunBound::Count(count),
                    kind: self.kind,
                    segment: seg_id,
                }))
            }
        }
    }
}

/// How a posting run knows where to stop. Exact v2 groups are
/// extent-delimited byte ranges; mask groups carry an id count.
enum RunBound {
    /// The group occupies `[data_offset, end)` in the segment's `.dat`.
    Extent(u64),
    /// Exactly this many delta-varint ids follow.
    Count(u32),
}

/// One contiguous posting run for a key inside a segment's `.dat` file.
struct PostingRun {
    dat_path: PathBuf,
    data_offset: u64,
    bound: RunBound,
    kind: IndexKind,
    segment: SegmentId,
}

struct RunReader {
    dat: BufReader<File>,
    /// Absolute `.dat` position of the next varint.
    pos: u64,
    /// Absolute `.dat` position where the group ends.
    end: u64,
    prev: Option<u32>,
    segment: SegmentId,
}

/// Lazy iterator over the game ids matching one exact key across all
/// segments. Opens each segment's `.dat` only when its run is reached and
/// decodes the delta-varint group sequentially, so peak memory does not
/// grow with list size.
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
                let RunBound::Extent(end) = run.bound else {
                    return Some(Err(crate::ChessBrowserError::DatabaseCorrupt(
                        "exact index lookup produced a count-bounded run".into(),
                    )));
                };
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
                    pos: run.data_offset,
                    end,
                    prev: None,
                    segment: run.segment,
                });
            }

            let reader = self.current.as_mut().expect("run reader just assigned");
            if reader.pos >= reader.end {
                self.current = None;
                continue;
            }

            match read_varint_with_len(&mut reader.dat) {
                Ok((delta, len)) => {
                    reader.pos += len as u64;
                    if reader.pos > reader.end {
                        return Some(Err(crate::ChessBrowserError::DatabaseCorrupt(
                            "exact index group overruns its recorded extent".into(),
                        )));
                    }
                    let id = reader.prev.map_or(delta, |p| p.wrapping_add(delta));
                    reader.prev = Some(id);
                    return Some(Ok(PositionPosting {
                        game_id: CbdbGameId(id),
                        segment: reader.segment,
                    }));
                }
                Err(e) => {
                    self.current = None;
                    return Some(Err(e));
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
                let RunBound::Count(count) = run.bound else {
                    return Some(Err(crate::ChessBrowserError::DatabaseCorrupt(
                        "mask index lookup produced an extent-bounded run".into(),
                    )));
                };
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
                },
                ExactPosting {
                    hash: 20,
                    game_id: CbdbGameId(segment),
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
            },
            ExactPosting {
                hash: 10,
                game_id: CbdbGameId(0),
            },
            ExactPosting {
                hash: 10,
                game_id: CbdbGameId(7),
            },
            ExactPosting {
                hash: 10,
                game_id: CbdbGameId(7),
            },
            ExactPosting {
                hash: 20,
                game_id: CbdbGameId(0),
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
    fn corrupt_exact_filters_are_permissive_not_panics() {
        let keys: Vec<u64> = (0..64u64).collect();
        let good = segment_filter::build_exact(&keys);

        // Zero-width filter: `% m_bits` would divide by zero.
        let mut zero = good.clone();
        zero[3..7].copy_from_slice(&0u32.to_le_bytes());
        // Claims more bits than the file holds: probes would index past it.
        let mut oversized = good.clone();
        oversized[3..7].copy_from_slice(&u32::MAX.to_le_bytes());
        // Truncated bit array.
        let truncated = good[..good.len() / 2].to_vec();

        for (name, bytes) in [("zero", zero), ("oversized", oversized), ("truncated", truncated)] {
            for key in 0..1_000u64 {
                assert!(segment_filter::exact_allows(&bytes, key), "{name} filter, key {key}");
            }
        }
        // The intact filter still answers from its bits.
        assert!(keys.iter().all(|&key| segment_filter::exact_allows(&good, key)));
    }

    #[test]
    fn short_mask_bitmap_is_permissive_not_a_panic() {
        let dir = std::env::temp_dir().join(format!("cbdb_mbs_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let bytes = segment_filter::build_mask_bitmap(&[5]);
        segment_filter::write(&dir, 0, &bytes[..97]).unwrap();
        assert!(segment_filter::allows(&dir, 0, IndexKind::Mask, 767));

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

#[cfg(test)]
mod exact_idx_tests {
    use super::exact_idx;
    use super::format;
    use std::io::{BufReader, Cursor};

    /// Ascending keys with realistic hash-like gaps: the blocked layout
    /// delta-encodes sorted keys, so samples must be sorted.
    fn sample_keys(n: u64) -> Vec<u64> {
        let mut keys: Vec<u64> = (0..n)
            .map(|i| i.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 8)
            .collect();
        keys.sort_unstable();
        keys
    }

    /// Builds a full "file" (32-byte header placeholder + payload).
    fn build_payload(keys: &[u64]) -> Vec<u8> {
        let mut builder = exact_idx::Builder::new();
        let mut offset = format::HEADER_SIZE as u64;
        for &key in keys {
            builder.push(key, offset);
            offset += (key % 7) + 1; // small varying group sizes
        }
        let mut full = vec![0u8; format::HEADER_SIZE];
        full.extend_from_slice(&builder.finish());
        full
    }

    #[test]
    fn decoder_roundtrips_every_entry_across_blocks() {
        let keys = sample_keys((exact_idx::BLOCK_STRIDE as u64) * 3 + 17);
        let payload = build_payload(&keys);
        let mut decoder = exact_idx::Decoder::new(
            BufReader::new(Cursor::new(payload.clone())),
            payload.len() as u64,
        )
        .unwrap()
        .expect("payload has entries");
        let mut roundtripped = Vec::new();
        while let Some((key, _offset)) = decoder.next_entry().unwrap() {
            roundtripped.push(key);
        }
        assert_eq!(roundtripped, keys);
    }

    #[test]
    fn locate_finds_keys_across_block_boundaries() {
        let keys = sample_keys((exact_idx::BLOCK_STRIDE as u64) * 2 + 5);
        let payload = build_payload(&keys);
        let payload_len = payload.len() as u64;

        for (i, &key) in keys.iter().enumerate() {
            let mut cursor = BufReader::new(Cursor::new(payload.clone()));
            let (offset, next) = exact_idx::locate(&mut cursor, payload_len, key)
                .unwrap()
                .unwrap_or_else(|| panic!("key {key} not located"));
            assert!(offset >= format::HEADER_SIZE as u64);
            if i + 1 < keys.len() {
                assert!(next.is_some(), "non-final key {key} must have a next offset");
                assert!(next.unwrap() > offset);
            } else {
                assert!(next.is_none(), "final key {key} must have no next offset");
            }
        }

        // Absent keys: between entries and above every entry.
        for &absent in &[u64::MAX, keys[keys.len() - 1] + 1] {
            let mut cursor = BufReader::new(Cursor::new(payload.clone()));
            assert_eq!(
                exact_idx::locate(&mut cursor, payload_len, absent).unwrap(),
                None,
                "absent key {absent}"
            );
        }
        let between = keys[0] + 1;
        if !keys.contains(&between) {
            let mut cursor = BufReader::new(Cursor::new(payload.clone()));
            assert_eq!(
                exact_idx::locate(&mut cursor, payload_len, between).unwrap(),
                None
            );
        }
    }

    #[test]
    fn empty_index_locates_nothing_and_decodes_nothing() {
        let payload = {
            let mut full = vec![0u8; format::HEADER_SIZE];
            full.extend_from_slice(&exact_idx::Builder::new().finish());
            full
        };
        let mut cursor = BufReader::new(Cursor::new(payload.clone()));
        assert!(exact_idx::read_footer(&mut cursor, payload.len() as u64)
            .unwrap()
            .is_none());
        let mut cursor = BufReader::new(Cursor::new(payload.clone()));
        assert_eq!(
            exact_idx::locate(&mut cursor, payload.len() as u64, 42).unwrap(),
            None
        );
        let decoder = exact_idx::Decoder::new(
            BufReader::new(Cursor::new(payload.clone())),
            payload.len() as u64,
        )
        .unwrap();
        assert!(decoder.is_none());
    }

    #[test]
    fn corrupt_fence_count_is_rejected() {
        let mut payload = build_payload(&sample_keys(10));
        // Fence count lives in the footer's second u32; corrupt it.
        let len = payload.len();
        payload[len - 8..len - 4].copy_from_slice(&999u32.to_le_bytes());
        let mut cursor = BufReader::new(Cursor::new(payload));
        assert!(exact_idx::read_footer(&mut cursor, len as u64).is_err());
    }
}
