//! Exact-position index segments, component version 3.
//!
//! A segment answers two questions about a position hash (`key`): which
//! games reach it, and which move each of them played from its first
//! occurrence of it. Most positions of a large database are reached by a
//! single game (94% of the keys of a 9.8M-game reference database), so the
//! two cases are stored apart:
//!
//! * **singles** — keys reached by one game: a dense table of fixed-width
//!   `(key, game id)` entries in the `.idx`;
//! * **multis** — keys reached by several games: a table of
//!   `(key, group offset)` entries in the `.idx`, each pointing at a posting
//!   group in the `.dat`.
//!
//! Both tables are sorted by key and addressed through a bucket directory
//! over the key's top bits (keys are Zobrist hashes, so buckets fill
//! evenly). An entry stores only the key bits its bucket does not imply, so
//! a lookup reads two directory words and binary-searches about a dozen
//! packed entries — one or two cache lines — and needs no bloom filter.
//!
//! `.idx` payload (after the 32-byte header):
//!
//! ```text
//! [single entries]    len × (key bits + id bits), LSB-first bit stream,
//!                     padded to whole 64-bit words
//! [multi entries]     len × (key bits + offset bits), same packing
//! [single directory]  (2^dir_bits + 1) × u32: first entry of each bucket
//! [multi directory]   (2^dir_bits + 1) × u32
//! [single codes]      optional: len × u16, the next move of each single
//! [footer]            72 bytes, see `Footer`
//! ```
//!
//! A multi group in the `.dat` (self-delimiting, so no extents are stored):
//!
//! ```text
//! varint n            games in the group (n >= 2)
//! varint d            distinct next-move codes (1 <= d <= n)
//! d × u16             the codes, ascending
//! ceil(n·w / 8) B     when d >= 2: each game's code as a w-bit index into
//!                     the codes (w = bits for d − 1), in game id order
//! n × varint          game ids, ascending, delta-coded (first absolute)
//! ```
//!
//! Next moves are [`move_code`]s. Segments written by appends (imports,
//! rebuild flushes, incremental syncs) also carry the code of every single,
//! so merging them loses nothing; compaction output drops single codes
//! (about 2 bytes per single), and a single that later merges into a group
//! contributes [`move_code::UNKNOWN`], which consumers resolve by replaying
//! that one game.

use std::fs::{self, File};
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use memmap2::Mmap;

use super::{HashingWriter, SegmentId};
use crate::{ChessBrowserError, Result, format};

/// Compact encoding of the move a game played from a position.
pub(crate) mod move_code {
    /// The position is the game's last: no move was played from it.
    pub(crate) const END: u16 = 0;
    /// The move is not stored (or could not be encoded): consumers replay
    /// the game to find it.
    pub(crate) const UNKNOWN: u16 = 0xFFFF;

    const PROMOTIONS: [u8; 6] = [0, b'n', b'b', b'r', b'q', b'k'];

    /// `from | to << 6 | promotion << 12` (squares a1 = 0 … h8 = 63,
    /// promotion 0 = none, then n b r q k). A real move never has
    /// `from == to`, so no move encodes to [`END`]; anything that is not a
    /// plain UCI move (null moves, malformed text) is [`UNKNOWN`].
    pub(crate) fn from_uci(uci: &str) -> u16 {
        let bytes = uci.as_bytes();
        if bytes.len() != 4 && bytes.len() != 5 {
            return UNKNOWN;
        }
        let square = |file: u8, rank: u8| -> Option<u16> {
            ((b'a'..=b'h').contains(&file) && (b'1'..=b'8').contains(&rank))
                .then(|| u16::from(rank - b'1') * 8 + u16::from(file - b'a'))
        };
        let (Some(from), Some(to)) = (square(bytes[0], bytes[1]), square(bytes[2], bytes[3]))
        else {
            return UNKNOWN;
        };
        if from == to {
            return UNKNOWN;
        }
        // Only the lowercase letters round-trip to the same text.
        let promotion = match bytes.get(4) {
            None => 0,
            Some(&letter) => match PROMOTIONS.iter().position(|&p| p == letter && p != 0) {
                Some(index) => index as u16,
                None => return UNKNOWN,
            },
        };
        from | to << 6 | promotion << 12
    }

    /// The UCI text of a move code; `None` for [`END`], [`UNKNOWN`] and
    /// values no encoder produces.
    pub(crate) fn to_uci(code: u16) -> Option<String> {
        if code == END || code == UNKNOWN {
            return None;
        }
        let from = code & 63;
        let to = (code >> 6) & 63;
        let promotion = usize::from(code >> 12);
        if from == to || promotion >= PROMOTIONS.len() {
            return None;
        }
        let mut out = String::with_capacity(5);
        for square in [from, to] {
            out.push(char::from(b'a' + (square % 8) as u8));
            out.push(char::from(b'1' + (square / 8) as u8));
        }
        if promotion != 0 {
            out.push(char::from(PROMOTIONS[promotion]));
        }
        Some(out)
    }
}

const FOOTER_SIZE: usize = 72;
const FOOTER_MAGIC: [u8; 4] = *b"XIF3";
/// Footer flag: the single codes section is present.
const FLAG_SINGLE_CODES: u32 = 1;
/// Directory cap: 2^30 buckets (4 GiB of directory) is far beyond any real
/// segment, and keeps a corrupt footer from implying absurd sizes.
const MAX_DIR_BITS: u8 = 30;
/// Payload cap: game ids are `u32`; group offsets get headroom past 4 GiB.
const MAX_PAYLOAD_BITS: u8 = 48;

fn corrupt(what: &str) -> ChessBrowserError {
    ChessBrowserError::DatabaseCorrupt(format!("exact index segment: {what}"))
}

/// Bits needed to store `max` (at least 1).
fn bits_for(max: u64) -> u8 {
    (u64::BITS - max.leading_zeros()).max(1) as u8
}

/// Directory size for a table of about `entries` keys: buckets of 16–32
/// entries. That is close to the smallest total size (each directory bit
/// doubles the directory and saves one key bit per entry), and a lookup
/// binary-searches a few cache lines. Planning from an overestimate costs
/// almost nothing: one extra bit roughly breaks even.
fn dir_bits_for(entries: u64) -> u8 {
    if entries < 32 {
        0
    } else {
        ((entries / 16).ilog2() as u8).min(MAX_DIR_BITS)
    }
}

/// Geometry of one packed table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct TableShape {
    len: u64,
    dir_bits: u8,
    payload_bits: u8,
}

impl TableShape {
    fn key_bits(self) -> u32 {
        64 - u32::from(self.dir_bits)
    }

    fn entry_bits(self) -> u32 {
        self.key_bits() + u32::from(self.payload_bits)
    }

    fn entries_bytes(self) -> Option<u64> {
        self.len
            .checked_mul(u64::from(self.entry_bits()))
            .map(|bits| bits.div_ceil(64) * 8)
    }

    fn buckets(self) -> u64 {
        1u64 << self.dir_bits
    }

    fn dir_bytes(self) -> u64 {
        (self.buckets() + 1) * 4
    }

    fn bucket_of(self, key: u64) -> u64 {
        if self.dir_bits == 0 {
            0
        } else {
            key >> self.key_bits()
        }
    }

    fn remainder(self, key: u64) -> u64 {
        key & low_mask(self.key_bits())
    }

    fn key(self, bucket: u64, remainder: u64) -> u64 {
        if self.dir_bits == 0 {
            remainder
        } else {
            bucket << self.key_bits() | remainder
        }
    }
}

fn low_mask(bits: u32) -> u64 {
    if bits >= 64 {
        u64::MAX
    } else {
        (1u64 << bits) - 1
    }
}

/// Reads `width` (≤ 112) bits starting `bit_offset` bits into `buf`; bytes
/// past the end of `buf` read as zero.
fn read_bits(buf: &[u8], bit_offset: u64, width: u32) -> u128 {
    let byte = (bit_offset / 8) as usize;
    let shift = (bit_offset % 8) as u32;
    let mut word = [0u8; 16];
    if byte < buf.len() {
        let n = (buf.len() - byte).min(16);
        word[..n].copy_from_slice(&buf[byte..byte + n]);
    }
    let value = u128::from_le_bytes(word) >> shift;
    if width >= 128 {
        value
    } else {
        value & ((1u128 << width) - 1)
    }
}

/// Decodes a LEB128 varint from `buf` at `*pos`.
fn varint_at(buf: &[u8], pos: &mut usize) -> Result<u64> {
    let mut value = 0u64;
    let mut shift = 0u32;
    loop {
        let Some(&byte) = buf.get(*pos) else {
            return Err(corrupt("truncated varint"));
        };
        *pos += 1;
        value |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Ok(value);
        }
        shift += 7;
        if shift >= 64 {
            return Err(corrupt("oversized varint"));
        }
    }
}

fn push_varint(out: &mut Vec<u8>, mut value: u64) {
    loop {
        let byte = (value as u8) & 0x7f;
        value >>= 7;
        if value == 0 {
            out.push(byte);
            return;
        }
        out.push(byte | 0x80);
    }
}

/// The 72-byte trailer describing an `.idx` payload.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Footer {
    singles: TableShape,
    multis: TableShape,
    singles_off: u64,
    multis_off: u64,
    singles_dir_off: u64,
    multis_dir_off: u64,
    /// Zero when the segment stores no single codes.
    single_codes_off: u64,
    max_game_id: u32,
    flags: u32,
}

impl Footer {
    fn encode(&self) -> [u8; FOOTER_SIZE] {
        let mut out = [0u8; FOOTER_SIZE];
        out[0..8].copy_from_slice(&self.singles.len.to_le_bytes());
        out[8..16].copy_from_slice(&self.multis.len.to_le_bytes());
        out[16..24].copy_from_slice(&self.singles_off.to_le_bytes());
        out[24..32].copy_from_slice(&self.multis_off.to_le_bytes());
        out[32..40].copy_from_slice(&self.singles_dir_off.to_le_bytes());
        out[40..48].copy_from_slice(&self.multis_dir_off.to_le_bytes());
        out[48..56].copy_from_slice(&self.single_codes_off.to_le_bytes());
        out[56..60].copy_from_slice(&self.max_game_id.to_le_bytes());
        out[60] = self.singles.dir_bits;
        out[61] = self.singles.payload_bits;
        out[62] = self.multis.dir_bits;
        out[63] = self.multis.payload_bits;
        out[64..68].copy_from_slice(&self.flags.to_le_bytes());
        out[68..72].copy_from_slice(&FOOTER_MAGIC);
        out
    }

    /// Parses and bounds-checks the footer of a whole `.idx` file, so every
    /// later read of the sections stays inside the file.
    fn parse(idx: &[u8]) -> Result<Self> {
        if idx.len() < format::HEADER_SIZE + FOOTER_SIZE {
            return Err(corrupt("index file is too short"));
        }
        let end = idx.len() - FOOTER_SIZE;
        let raw = &idx[end..];
        if raw[68..72] != FOOTER_MAGIC {
            return Err(corrupt("bad footer magic"));
        }
        let u64_at = |at: usize| u64::from_le_bytes(raw[at..at + 8].try_into().unwrap());
        let footer = Self {
            singles: TableShape {
                len: u64_at(0),
                dir_bits: raw[60],
                payload_bits: raw[61],
            },
            multis: TableShape {
                len: u64_at(8),
                dir_bits: raw[62],
                payload_bits: raw[63],
            },
            singles_off: u64_at(16),
            multis_off: u64_at(24),
            singles_dir_off: u64_at(32),
            multis_dir_off: u64_at(40),
            single_codes_off: u64_at(48),
            max_game_id: u32::from_le_bytes(raw[56..60].try_into().unwrap()),
            flags: u32::from_le_bytes(raw[64..68].try_into().unwrap()),
        };

        let end = end as u64;
        let within = |off: u64, len: Option<u64>| -> bool {
            off >= format::HEADER_SIZE as u64
                && len
                    .and_then(|len| off.checked_add(len))
                    .is_some_and(|stop| stop <= end)
        };
        for table in [footer.singles, footer.multis] {
            if table.dir_bits > MAX_DIR_BITS
                || table.payload_bits == 0
                || table.payload_bits > MAX_PAYLOAD_BITS
                || table.len > u64::from(u32::MAX)
            {
                return Err(corrupt("footer describes an impossible table"));
            }
        }
        if footer.singles.payload_bits > 32 {
            return Err(corrupt("game ids wider than 32 bits"));
        }
        let codes_len = footer.singles.len.checked_mul(2);
        let has_codes = footer.flags & FLAG_SINGLE_CODES != 0;
        if !within(footer.singles_off, footer.singles.entries_bytes())
            || !within(footer.multis_off, footer.multis.entries_bytes())
            || !within(footer.singles_dir_off, Some(footer.singles.dir_bytes()))
            || !within(footer.multis_dir_off, Some(footer.multis.dir_bytes()))
            || (has_codes && !within(footer.single_codes_off, codes_len))
        {
            return Err(corrupt("footer points outside the file"));
        }
        Ok(footer)
    }
}

/// Maps one segment file after checking its header is an exact-index
/// header at this build's version.
fn map_segment_file(path: &Path) -> Result<Mmap> {
    let file = File::open(path).map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            ChessBrowserError::DatabaseCorrupt(format!(
                "Database index segment is missing: {}",
                path.display()
            ))
        } else {
            ChessBrowserError::Io(error)
        }
    })?;
    if file.metadata()?.len() < format::HEADER_SIZE as u64 {
        return Err(corrupt("file is shorter than its header"));
    }
    // Safety: sealed segment files are immutable — new segments get new
    // ids and old ones are only deleted, never rewritten or truncated.
    let map = unsafe { Mmap::map(&file) }?;
    let header = format::Header::decode(map[..format::HEADER_SIZE].try_into().unwrap())?;
    if header.component_id != format::component::EXACT_INDEX {
        return Err(ChessBrowserError::InvalidFormat(
            "segment file carries the wrong component id".into(),
        ));
    }
    header.ensure_current()?;
    Ok(map)
}

/// Read view of one packed table inside a mapped `.idx`.
#[derive(Clone, Copy)]
struct TableView<'a> {
    shape: TableShape,
    entries: &'a [u8],
    dir: &'a [u8],
}

impl<'a> TableView<'a> {
    fn new(idx: &'a [u8], shape: TableShape, entries_off: u64, dir_off: u64) -> Self {
        // `Footer::parse` proved both ranges lie inside the file.
        let entries_len = shape.entries_bytes().unwrap_or(0) as usize;
        let entries = &idx[entries_off as usize..entries_off as usize + entries_len];
        let dir = &idx[dir_off as usize..dir_off as usize + shape.dir_bytes() as usize];
        Self {
            shape,
            entries,
            dir,
        }
    }

    fn dir(&self, bucket: u64) -> u64 {
        let at = bucket as usize * 4;
        u64::from(u32::from_le_bytes(self.dir[at..at + 4].try_into().unwrap()))
    }

    /// `(key remainder, payload)` of entry `index`.
    fn entry(&self, index: u64) -> (u64, u64) {
        let bits = self.shape.entry_bits();
        let value = read_bits(self.entries, index * u64::from(bits), bits);
        let key_bits = self.shape.key_bits();
        let remainder = value as u64 & low_mask(key_bits);
        let payload = (value >> key_bits) as u64;
        (remainder, payload)
    }

    /// Entry range of `bucket`, validated against the table length.
    fn bucket_range(&self, bucket: u64) -> Result<(u64, u64)> {
        let (lo, hi) = (self.dir(bucket), self.dir(bucket + 1));
        if lo > hi || hi > self.shape.len {
            return Err(corrupt("directory is out of order"));
        }
        Ok((lo, hi))
    }

    /// Finds `key`: its entry index and payload.
    fn find(&self, key: u64) -> Result<Option<(u64, u64)>> {
        if self.shape.len == 0 {
            return Ok(None);
        }
        let (mut lo, mut hi) = self.bucket_range(self.shape.bucket_of(key))?;
        let wanted = self.shape.remainder(key);
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            let (remainder, payload) = self.entry(mid);
            match remainder.cmp(&wanted) {
                std::cmp::Ordering::Less => lo = mid + 1,
                std::cmp::Ordering::Greater => hi = mid,
                std::cmp::Ordering::Equal => return Ok(Some((mid, payload))),
            }
        }
        Ok(None)
    }
}

/// What a segment stores for one key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Hit {
    /// One game reaches the key; `code` is [`move_code::UNKNOWN`] when the
    /// segment stores no single codes.
    Single { game_id: u32, code: u16 },
    /// Several games: a posting group at this `.dat` offset.
    Multi { offset: u64 },
}

/// A mapped, validated v3 segment.
pub(crate) struct Segment {
    id: SegmentId,
    idx: Mmap,
    dat: Arc<Mmap>,
    footer: Footer,
}

impl Segment {
    pub(crate) fn open(idx_path: &Path, dat_path: &Path, id: SegmentId) -> Result<Self> {
        let idx = map_segment_file(idx_path)?;
        let dat = Arc::new(map_segment_file(dat_path)?);
        let footer = Footer::parse(&idx)?;
        Ok(Self {
            id,
            idx,
            dat,
            footer,
        })
    }

    pub(crate) fn id(&self) -> SegmentId {
        self.id
    }

    fn singles(&self) -> TableView<'_> {
        TableView::new(
            &self.idx,
            self.footer.singles,
            self.footer.singles_off,
            self.footer.singles_dir_off,
        )
    }

    fn multis(&self) -> TableView<'_> {
        TableView::new(
            &self.idx,
            self.footer.multis,
            self.footer.multis_off,
            self.footer.multis_dir_off,
        )
    }

    fn single_code(&self, index: u64) -> u16 {
        if self.footer.flags & FLAG_SINGLE_CODES == 0 {
            return move_code::UNKNOWN;
        }
        let at = (self.footer.single_codes_off + index * 2) as usize;
        u16::from_le_bytes(self.idx[at..at + 2].try_into().unwrap())
    }

    pub(crate) fn single_count(&self) -> u64 {
        self.footer.singles.len
    }

    pub(crate) fn multi_count(&self) -> u64 {
        self.footer.multis.len
    }

    pub(crate) fn max_game_id(&self) -> u32 {
        self.footer.max_game_id
    }

    pub(crate) fn lookup(&self, key: u64) -> Result<Option<Hit>> {
        if let Some((index, game_id)) = self.singles().find(key)? {
            return Ok(Some(Hit::Single {
                game_id: game_id as u32,
                code: self.single_code(index),
            }));
        }
        Ok(self
            .multis()
            .find(key)?
            .map(|(_, offset)| Hit::Multi { offset }))
    }

    /// Decoder over the group at `offset`.
    pub(crate) fn group(&self, offset: u64) -> Result<GroupReader> {
        GroupReader::open(Arc::clone(&self.dat), offset)
    }

    /// Every key of the segment in ascending order, for merges.
    pub(crate) fn cursor(&self) -> Cursor<'_> {
        Cursor {
            segment: self,
            singles: TableIter::new(self.singles()),
            multis: TableIter::new(self.multis()),
        }
    }
}

/// Streaming decoder over one posting group: yields `(game id, code)` in
/// ascending game id order. Holds the `.dat` mapping, so it outlives the
/// [`Segment`] it came from.
pub(crate) struct GroupReader {
    dat: Arc<Mmap>,
    remaining: u64,
    index: u64,
    codes: Vec<u16>,
    width: u32,
    bits_start: usize,
    bits_end: usize,
    ids_pos: usize,
    prev: Option<u32>,
}

impl GroupReader {
    fn open(dat: Arc<Mmap>, offset: u64) -> Result<Self> {
        let buf: &[u8] = &dat;
        if offset < format::HEADER_SIZE as u64 || offset >= buf.len() as u64 {
            return Err(corrupt("group offset is outside the data file"));
        }
        let mut pos = offset as usize;
        let n = varint_at(buf, &mut pos)?;
        let d = varint_at(buf, &mut pos)?;
        if n < 2 || d == 0 || d > n {
            return Err(corrupt("malformed group header"));
        }
        let codes_end = (d as usize)
            .checked_mul(2)
            .and_then(|len| pos.checked_add(len))
            .filter(|&end| end <= buf.len())
            .ok_or_else(|| corrupt("group codes run past the file"))?;
        let codes: Vec<u16> = buf[pos..codes_end]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| u16::from_le_bytes(*pair))
            .collect();
        pos = codes_end;
        let width = if d == 1 {
            0
        } else {
            u32::from(bits_for(d - 1))
        };
        let bits_len = n
            .checked_mul(u64::from(width))
            .map(|bits| bits.div_ceil(8))
            .ok_or_else(|| corrupt("group is too large"))?;
        let bits_end = (pos as u64)
            .checked_add(bits_len)
            .filter(|&end| end <= buf.len() as u64)
            .ok_or_else(|| corrupt("group codes run past the file"))?
            as usize;
        // Every id takes at least one byte.
        if n > (buf.len() - bits_end) as u64 {
            return Err(corrupt("group ids run past the file"));
        }
        Ok(Self {
            dat: Arc::clone(&dat),
            remaining: n,
            index: 0,
            codes,
            width,
            bits_start: pos,
            bits_end,
            ids_pos: bits_end,
            prev: None,
        })
    }

    /// The next `(game id, code)`, or `None` once the group is exhausted.
    pub(crate) fn next_posting(&mut self) -> Result<Option<(u32, u16)>> {
        if self.remaining == 0 {
            return Ok(None);
        }
        let delta = varint_at(&self.dat, &mut self.ids_pos)?;
        let id = match self.prev {
            None => u32::try_from(delta).ok(),
            Some(prev) => u32::try_from(delta)
                .ok()
                .filter(|&delta| delta > 0)
                .and_then(|delta| prev.checked_add(delta)),
        }
        .ok_or_else(|| corrupt("group ids are not ascending"))?;
        self.prev = Some(id);
        let code = if self.width == 0 {
            self.codes[0]
        } else {
            let slot = read_bits(
                &self.dat[self.bits_start..self.bits_end],
                self.index * u64::from(self.width),
                self.width,
            ) as usize;
            *self
                .codes
                .get(slot)
                .ok_or_else(|| corrupt("group code index out of range"))?
        };
        self.index += 1;
        self.remaining -= 1;
        Ok(Some((id, code)))
    }
}

/// Sequential walk over one table, tracking the bucket so full keys can be
/// rebuilt from the stored remainders.
struct TableIter<'a> {
    view: TableView<'a>,
    index: u64,
    bucket: u64,
}

impl<'a> TableIter<'a> {
    fn new(view: TableView<'a>) -> Self {
        Self {
            view,
            index: 0,
            bucket: 0,
        }
    }

    /// `(key, entry index, payload)` of the current entry.
    fn current(&mut self) -> Result<Option<(u64, u64, u64)>> {
        if self.index >= self.view.shape.len {
            return Ok(None);
        }
        let buckets = self.view.shape.buckets();
        while self.view.dir(self.bucket + 1) <= self.index {
            self.bucket += 1;
            if self.bucket >= buckets {
                return Err(corrupt("directory does not cover every entry"));
            }
        }
        let (remainder, payload) = self.view.entry(self.index);
        Ok(Some((
            self.view.shape.key(self.bucket, remainder),
            self.index,
            payload,
        )))
    }
}

/// Merges a segment's two tables back into one ascending key stream.
pub(crate) struct Cursor<'a> {
    segment: &'a Segment,
    singles: TableIter<'a>,
    multis: TableIter<'a>,
}

impl Cursor<'_> {
    /// The next `(key, hit)` in ascending key order.
    pub(crate) fn next_entry(&mut self) -> Result<Option<(u64, Hit)>> {
        let single = self.singles.current()?;
        let multi = self.multis.current()?;
        let take_single = match (single, multi) {
            (None, None) => return Ok(None),
            (Some(_), None) => true,
            (None, Some(_)) => false,
            (Some((single_key, ..)), Some((multi_key, ..))) => {
                if single_key == multi_key {
                    return Err(corrupt("key stored as both single and group"));
                }
                single_key < multi_key
            }
        };
        if take_single {
            let (key, index, game_id) = single.unwrap();
            self.singles.index += 1;
            Ok(Some((
                key,
                Hit::Single {
                    game_id: game_id as u32,
                    code: self.segment.single_code(index),
                },
            )))
        } else {
            let (key, _, offset) = multi.unwrap();
            self.multis.index += 1;
            Ok(Some((key, Hit::Multi { offset })))
        }
    }
}

/// What a [`SegmentWriter`] is planned for. The singles table streams
/// straight into the `.idx`, so its widths are fixed before the first key:
/// streamed writers (merges) plan from upper bounds.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SegmentPlan {
    /// Upper bound on the singles (sizes the directory).
    pub singles: u64,
    /// Upper bound on every game id.
    pub max_game_id: u32,
    /// Store each single's next-move code (appends do; compaction drops them).
    pub single_codes: bool,
}

/// Accumulates bits LSB-first and writes whole 64-bit words.
#[derive(Default)]
struct BitPacker {
    acc: u128,
    filled: u32,
}

impl BitPacker {
    fn push(&mut self, out: &mut impl Write, value: u128, width: u32) -> Result<()> {
        // Split wide values so `acc` never overflows (filled < 64 here).
        let (low, high) = if width > 64 {
            (
                value & u128::from(u64::MAX),
                Some((value >> 64, width - 64)),
            )
        } else {
            (value, None)
        };
        self.push_word(out, low, width.min(64))?;
        if let Some((value, width)) = high {
            self.push_word(out, value, width)?;
        }
        Ok(())
    }

    fn push_word(&mut self, out: &mut impl Write, value: u128, width: u32) -> Result<()> {
        self.acc |= value << self.filled;
        self.filled += width;
        if self.filled >= 64 {
            out.write_all(&(self.acc as u64).to_le_bytes())?;
            self.acc >>= 64;
            self.filled -= 64;
        }
        Ok(())
    }

    /// Writes the partial last word, zero-padded.
    fn finish(&mut self, out: &mut impl Write) -> Result<()> {
        if self.filled > 0 {
            out.write_all(&(self.acc as u64).to_le_bytes())?;
            self.acc = 0;
            self.filled = 0;
        }
        Ok(())
    }
}

/// Streams one table's packed entries and directory.
struct TableBuilder {
    shape: TableShape,
    packer: BitPacker,
    next_bucket: u64,
    count: u64,
}

impl TableBuilder {
    fn new(dir_bits: u8, payload_bits: u8) -> Self {
        Self {
            shape: TableShape {
                len: 0,
                dir_bits,
                payload_bits,
            },
            packer: BitPacker::default(),
            next_bucket: 0,
            count: 0,
        }
    }

    fn push(
        &mut self,
        entries: &mut impl Write,
        dir: &mut impl Write,
        key: u64,
        payload: u64,
    ) -> Result<()> {
        if payload >> self.shape.payload_bits != 0 {
            return Err(ChessBrowserError::Other(
                "exact index segment outgrew its planned entry width".into(),
            ));
        }
        if self.count >= u64::from(u32::MAX) {
            return Err(ChessBrowserError::Other(
                "exact index segment holds too many keys; compact into smaller segments".into(),
            ));
        }
        let bucket = self.shape.bucket_of(key);
        while self.next_bucket <= bucket {
            dir.write_all(&(self.count as u32).to_le_bytes())?;
            self.next_bucket += 1;
        }
        let value =
            u128::from(self.shape.remainder(key)) | u128::from(payload) << self.shape.key_bits();
        self.packer.push(entries, value, self.shape.entry_bits())?;
        self.count += 1;
        Ok(())
    }

    /// Closes the table; returns its final shape.
    fn finish(&mut self, entries: &mut impl Write, dir: &mut impl Write) -> Result<TableShape> {
        self.packer.finish(entries)?;
        while self.next_bucket <= self.shape.buckets() {
            dir.write_all(&(self.count as u32).to_le_bytes())?;
            self.next_bucket += 1;
        }
        self.shape.len = self.count;
        Ok(self.shape)
    }
}

/// Encodes one posting group (ids ascending and unique, at least two).
fn encode_group(out: &mut Vec<u8>, postings: &[(u32, u16)], codes: &mut Vec<u16>) {
    out.clear();
    codes.clear();
    codes.extend(postings.iter().map(|&(_, code)| code));
    codes.sort_unstable();
    codes.dedup();
    push_varint(out, postings.len() as u64);
    push_varint(out, codes.len() as u64);
    for code in codes.iter() {
        out.extend_from_slice(&code.to_le_bytes());
    }
    if codes.len() > 1 {
        let width = u32::from(bits_for(codes.len() as u64 - 1));
        let mut acc = 0u64;
        let mut filled = 0u32;
        for &(_, code) in postings {
            // The code is in `codes` by construction.
            let slot = codes.binary_search(&code).unwrap_or(0) as u64;
            acc |= slot << filled;
            filled += width;
            while filled >= 8 {
                out.push(acc as u8);
                acc >>= 8;
                filled -= 8;
            }
        }
        if filled > 0 {
            out.push(acc as u8);
        }
    }
    let mut prev: Option<u32> = None;
    for &(id, _) in postings {
        push_varint(out, u64::from(prev.map_or(id, |prev| id - prev)));
        prev = Some(id);
    }
}

/// Temporary section files of a segment being written. Named `seg_NNNNN.*`
/// so the open-time orphan sweep removes them after a crash.
const PARTS: [&str; 4] = ["mraw", "sdir", "mdir", "scod"];

fn part_path(dir: &Path, id: SegmentId, part: &str) -> PathBuf {
    dir.join(format!("seg_{id:05}.{part}"))
}

/// Deletes every file of segment `id` (best effort): used when a segment
/// could not be completed.
pub(crate) fn remove_segment_files(dir: &Path, id: SegmentId) {
    for ext in ["idx", "dat"].into_iter().chain(PARTS) {
        let _ = fs::remove_file(part_path(dir, id, ext));
    }
}

/// Writes one v3 segment in a single pass over ascending keys.
///
/// Singles stream straight into the `.idx`; group entries go to a raw
/// temporary file as `(key, offset)` pairs and are packed at the end, once
/// their count and the `.dat` size fix the exact widths.
pub(crate) struct SegmentWriter {
    dir: PathBuf,
    id: SegmentId,
    idx: BufWriter<HashingWriter<File>>,
    dat: BufWriter<HashingWriter<File>>,
    dat_pos: u64,
    singles: TableBuilder,
    singles_dir: BufWriter<File>,
    single_codes: Option<BufWriter<File>>,
    multis_raw: BufWriter<File>,
    multi_count: u64,
    max_game_id: u32,
    last_key: Option<u64>,
    group: Vec<u8>,
    group_codes: Vec<u16>,
}

impl SegmentWriter {
    pub(crate) fn create(dir: &Path, id: SegmentId, plan: SegmentPlan) -> Result<Self> {
        let placeholder = format::Header::new(format::component::EXACT_INDEX).encode();
        let mut idx = BufWriter::new(HashingWriter::new(File::create(part_path(dir, id, "idx"))?));
        // The header is not part of the checksummed payload.
        idx.get_mut().inner.write_all(&placeholder)?;
        let mut dat = BufWriter::new(HashingWriter::new(File::create(part_path(dir, id, "dat"))?));
        dat.get_mut().inner.write_all(&placeholder)?;
        let create = |part: &str| -> Result<BufWriter<File>> {
            let file = fs::OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(true)
                .open(part_path(dir, id, part))?;
            Ok(BufWriter::new(file))
        };
        Ok(Self {
            dir: dir.to_path_buf(),
            id,
            idx,
            dat,
            dat_pos: format::HEADER_SIZE as u64,
            singles: TableBuilder::new(
                dir_bits_for(plan.singles),
                bits_for(u64::from(plan.max_game_id)),
            ),
            singles_dir: create("sdir")?,
            single_codes: if plan.single_codes {
                Some(create("scod")?)
            } else {
                None
            },
            multis_raw: create("mraw")?,
            multi_count: 0,
            max_game_id: 0,
            last_key: None,
            group: Vec::new(),
            group_codes: Vec::new(),
        })
    }

    fn advance_key(&mut self, key: u64) -> Result<()> {
        if self.last_key.is_some_and(|last| last >= key) {
            return Err(ChessBrowserError::Other(
                "exact index keys must be written in ascending order".into(),
            ));
        }
        self.last_key = Some(key);
        Ok(())
    }

    pub(crate) fn push_single(&mut self, key: u64, game_id: u32, code: u16) -> Result<()> {
        self.advance_key(key)?;
        self.singles.push(
            &mut self.idx,
            &mut self.singles_dir,
            key,
            u64::from(game_id),
        )?;
        if let Some(codes) = &mut self.single_codes {
            codes.write_all(&code.to_le_bytes())?;
        }
        self.max_game_id = self.max_game_id.max(game_id);
        Ok(())
    }

    /// `postings`: at least two `(game id, code)`, ids ascending and unique.
    pub(crate) fn push_group(&mut self, key: u64, postings: &[(u32, u16)]) -> Result<()> {
        debug_assert!(postings.len() >= 2);
        debug_assert!(postings.windows(2).all(|pair| pair[0].0 < pair[1].0));
        self.advance_key(key)?;
        let offset = self.dat_pos;
        encode_group(&mut self.group, postings, &mut self.group_codes);
        self.dat.write_all(&self.group)?;
        self.dat_pos += self.group.len() as u64;
        self.multis_raw.write_all(&key.to_le_bytes())?;
        self.multis_raw.write_all(&offset.to_le_bytes())?;
        self.multi_count += 1;
        if let Some(&(last, _)) = postings.last() {
            self.max_game_id = self.max_game_id.max(last);
        }
        Ok(())
    }

    /// Assembles the `.idx`, seals both files and removes the part files.
    /// Returns `(singles, multis)`. On error the caller deletes the
    /// segment with [`remove_segment_files`].
    pub(crate) fn finish(self) -> Result<(u64, u64)> {
        let (dir, id) = (self.dir.clone(), self.id);
        let result = self.finish_inner();
        for part in PARTS {
            let _ = fs::remove_file(part_path(&dir, id, part));
        }
        result
    }

    fn finish_inner(self) -> Result<(u64, u64)> {
        let Self {
            mut idx,
            dat,
            dat_pos,
            mut singles,
            mut singles_dir,
            single_codes,
            multis_raw,
            multi_count,
            max_game_id,
            dir,
            id,
            ..
        } = self;
        let singles = singles.finish(&mut idx, &mut singles_dir)?;

        // Pack the group entries now that their count and widths are known.
        let mut multis_dir = BufWriter::new(
            fs::OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(true)
                .open(part_path(&dir, id, "mdir"))?,
        );
        let mut multis = TableBuilder::new(dir_bits_for(multi_count), bits_for(dat_pos));
        let mut raw = std::io::BufReader::new(rewind(multis_raw)?);
        let mut pair = [0u8; 16];
        for _ in 0..multi_count {
            std::io::Read::read_exact(&mut raw, &mut pair)?;
            let key = u64::from_le_bytes(pair[0..8].try_into().unwrap());
            let offset = u64::from_le_bytes(pair[8..16].try_into().unwrap());
            multis.push(&mut idx, &mut multis_dir, key, offset)?;
        }
        let multis = multis.finish(&mut idx, &mut multis_dir)?;

        let singles_off = format::HEADER_SIZE as u64;
        let multis_off = singles_off + singles.entries_bytes().unwrap_or(0);
        let singles_dir_off = multis_off + multis.entries_bytes().unwrap_or(0);
        let multis_dir_off = singles_dir_off + singles.dir_bytes();
        let codes_off = multis_dir_off + multis.dir_bytes();
        let has_codes = single_codes.is_some();

        let mut parts = vec![singles_dir, multis_dir];
        parts.extend(single_codes);
        for part in parts {
            std::io::copy(&mut rewind(part)?, &mut idx)?;
        }

        let footer = Footer {
            singles,
            multis,
            singles_off,
            multis_off,
            singles_dir_off,
            multis_dir_off,
            single_codes_off: if has_codes { codes_off } else { 0 },
            max_game_id,
            flags: if has_codes { FLAG_SINGLE_CODES } else { 0 },
        };
        idx.write_all(&footer.encode())?;

        seal(idx)?;
        seal(dat)?;
        Ok((singles.len, multis.len))
    }
}

/// Flushes a temporary part file and seeks it back to its start.
fn rewind(part: BufWriter<File>) -> Result<File> {
    let mut file = part
        .into_inner()
        .map_err(|e| ChessBrowserError::Io(e.into_error()))?;
    file.seek(SeekFrom::Start(0))?;
    Ok(file)
}

/// Flushes a hashed segment stream and rewrites its header as sealed with
/// the payload checksum (everything after the header).
fn seal(writer: BufWriter<HashingWriter<File>>) -> Result<()> {
    let hashing = writer
        .into_inner()
        .map_err(|e| ChessBrowserError::Io(e.into_error()))?;
    let checksum = hashing.checksum();
    let mut file = hashing.inner;
    file.seek(SeekFrom::Start(0))?;
    file.write_all(
        &format::Header::new(format::component::EXACT_INDEX)
            .sealed(checksum)
            .encode(),
    )?;
    file.sync_data()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn temp_dir(tag: &str) -> PathBuf {
        static COUNTER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = COUNTER.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let dir =
            std::env::temp_dir().join(format!("cbdb_exact3_{tag}_{}_{n}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Deterministic hash-like keys.
    fn key(i: u64) -> u64 {
        i.wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(17) ^ 0x5DEE_CE66_D1CE_4E5B
    }

    /// Writes `entries` (any order) as one segment and opens it.
    fn write(
        dir: &Path,
        id: SegmentId,
        entries: &BTreeMap<u64, Vec<(u32, u16)>>,
        codes: bool,
    ) -> Segment {
        let singles = entries.values().filter(|v| v.len() == 1).count() as u64;
        let max_game_id = entries.values().flatten().map(|p| p.0).max().unwrap_or(0);
        let mut writer = SegmentWriter::create(
            dir,
            id,
            SegmentPlan {
                singles,
                max_game_id,
                single_codes: codes,
            },
        )
        .unwrap();
        for (&key, postings) in entries {
            match postings.as_slice() {
                [(id, code)] => writer.push_single(key, *id, *code).unwrap(),
                _ => writer.push_group(key, postings).unwrap(),
            }
        }
        writer.finish().unwrap();
        for part in PARTS {
            assert!(!part_path(dir, id, part).exists(), "{part} left behind");
        }
        Segment::open(&part_path(dir, id, "idx"), &part_path(dir, id, "dat"), id).unwrap()
    }

    fn postings_of(segment: &Segment, key: u64) -> Option<Vec<(u32, u16)>> {
        match segment.lookup(key).unwrap()? {
            Hit::Single { game_id, code } => Some(vec![(game_id, code)]),
            Hit::Multi { offset } => {
                let mut reader = segment.group(offset).unwrap();
                let mut out = Vec::new();
                while let Some(posting) = reader.next_posting().unwrap() {
                    out.push(posting);
                }
                Some(out)
            }
        }
    }

    fn sample(n: u64) -> BTreeMap<u64, Vec<(u32, u16)>> {
        let mut entries = BTreeMap::new();
        for i in 0..n {
            let size = match i % 10 {
                0 => 2,
                1 => 3 + (i % 40) as usize,
                2 if i % 1000 == 2 => 5000,
                _ => 1,
            };
            let postings: Vec<(u32, u16)> = (0..size)
                .map(|g| {
                    let id = (i as u32 % 97) + g as u32 * (1 + (i as u32 % 300));
                    // A few distinct codes per group, plus END and UNKNOWN.
                    let code = match g % 5 {
                        0 => move_code::from_uci("e2e4"),
                        1 => move_code::from_uci("g1f3"),
                        2 => move_code::END,
                        3 => move_code::UNKNOWN,
                        _ => move_code::from_uci("a7a8q"),
                    };
                    (id, code)
                })
                .collect();
            entries.insert(key(i), postings);
        }
        entries
    }

    #[test]
    fn move_codes_roundtrip_uci_text() {
        for uci in [
            "e2e4", "e1g1", "e1h1", "a7a8q", "h2h1n", "b7c8r", "g7g8b", "e7e8k", "h8a1",
        ] {
            let code = move_code::from_uci(uci);
            assert_ne!(code, move_code::UNKNOWN, "{uci}");
            assert_ne!(code, move_code::END, "{uci}");
            assert_eq!(move_code::to_uci(code).as_deref(), Some(uci));
        }
        for bad in [
            "", "0000", "e2e2", "e2e9", "i2e4", "e7e8Q", "e7e8x", "e2e4qq", "E2E4",
        ] {
            assert_eq!(move_code::from_uci(bad), move_code::UNKNOWN, "{bad}");
        }
        assert_eq!(move_code::to_uci(move_code::END), None);
        assert_eq!(move_code::to_uci(move_code::UNKNOWN), None);
    }

    #[test]
    fn segment_roundtrips_singles_groups_and_codes() {
        let dir = temp_dir("roundtrip");
        let entries = sample(20_000);
        for codes in [true, false] {
            let id = u32::from(codes);
            let segment = write(&dir, id, &entries, codes);
            let singles = entries.values().filter(|v| v.len() == 1).count() as u64;
            assert_eq!(segment.single_count(), singles);
            assert_eq!(segment.multi_count(), entries.len() as u64 - singles);
            for (&k, postings) in &entries {
                let mut expected = postings.clone();
                if postings.len() == 1 && !codes {
                    expected[0].1 = move_code::UNKNOWN;
                }
                assert_eq!(
                    postings_of(&segment, k).as_ref(),
                    Some(&expected),
                    "key {k:x}"
                );
            }
            // Absent keys, including neighbours of present ones.
            for i in 20_000..25_000 {
                assert_eq!(postings_of(&segment, key(i)), None);
            }
            for &k in entries.keys().take(500) {
                for probe in [k.wrapping_add(1), k.wrapping_sub(1)] {
                    if !entries.contains_key(&probe) {
                        assert_eq!(postings_of(&segment, probe), None);
                    }
                }
            }
            // The cursor replays every key in order.
            let mut cursor = segment.cursor();
            let mut seen = Vec::new();
            while let Some((k, _)) = cursor.next_entry().unwrap() {
                seen.push(k);
            }
            assert_eq!(seen, entries.keys().copied().collect::<Vec<_>>());
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn tiny_and_empty_segments_work() {
        let dir = temp_dir("tiny");
        let empty = write(&dir, 0, &BTreeMap::new(), true);
        assert_eq!(empty.lookup(42).unwrap(), None);
        assert_eq!(empty.cursor().next_entry().unwrap(), None);

        let mut one = BTreeMap::new();
        one.insert(u64::MAX, vec![(7, move_code::END)]);
        one.insert(0, vec![(1, 5), (u32::MAX, 6)]);
        let segment = write(&dir, 1, &one, true);
        assert_eq!(
            postings_of(&segment, u64::MAX),
            Some(vec![(7, move_code::END)])
        );
        assert_eq!(postings_of(&segment, 0), Some(vec![(1, 5), (u32::MAX, 6)]));
        assert_eq!(postings_of(&segment, 1), None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn writer_rejects_unordered_keys() {
        let dir = temp_dir("order");
        let mut writer = SegmentWriter::create(
            &dir,
            0,
            SegmentPlan {
                singles: 2,
                max_game_id: 10,
                single_codes: true,
            },
        )
        .unwrap();
        writer.push_single(5, 1, 0).unwrap();
        assert!(writer.push_single(5, 2, 0).is_err());
        assert!(writer.push_single(4, 2, 0).is_err());
        drop(writer);
        remove_segment_files(&dir, 0);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupt_segments_error_instead_of_panicking() {
        let dir = temp_dir("corrupt");
        let entries = sample(3_000);
        drop(write(&dir, 0, &entries, true));
        let idx = part_path(&dir, 0, "idx");
        let dat = part_path(&dir, 0, "dat");
        let pristine_idx = fs::read(&idx).unwrap();
        let pristine_dat = fs::read(&dat).unwrap();

        // Truncated index: the footer is gone.
        fs::write(&idx, &pristine_idx[..pristine_idx.len() - 10]).unwrap();
        assert!(Segment::open(&idx, &dat, 0).is_err());

        // Footer offsets pointing past the end.
        let mut bad = pristine_idx.clone();
        let at = bad.len() - FOOTER_SIZE + 32;
        bad[at..at + 8].copy_from_slice(&u64::MAX.to_le_bytes());
        fs::write(&idx, &bad).unwrap();
        assert!(Segment::open(&idx, &dat, 0).is_err());

        // Scrambled entries and data: lookups and merges may fail, never panic.
        fs::write(&idx, &pristine_idx).unwrap();
        let mut scrambled = pristine_dat.clone();
        for (i, byte) in scrambled.iter_mut().enumerate().skip(format::HEADER_SIZE) {
            *byte = byte.wrapping_mul(31).wrapping_add(i as u8);
        }
        fs::write(&dat, &scrambled).unwrap();
        let segment = Segment::open(&idx, &dat, 0).unwrap();
        for &k in entries.keys() {
            if let Ok(Some(Hit::Multi { offset })) = segment.lookup(k)
                && let Ok(mut reader) = segment.group(offset)
            {
                while let Ok(Some(_)) = reader.next_posting() {}
            }
        }
        let mut scrambled_idx = pristine_idx.clone();
        let footer_at = scrambled_idx.len() - FOOTER_SIZE;
        for (i, byte) in scrambled_idx[format::HEADER_SIZE..footer_at]
            .iter_mut()
            .enumerate()
        {
            *byte ^= (i as u8).wrapping_mul(13) | 1;
        }
        fs::write(&idx, &scrambled_idx).unwrap();
        fs::write(&dat, &pristine_dat).unwrap();
        let segment = Segment::open(&idx, &dat, 0).unwrap();
        for &k in entries.keys() {
            let _ = segment.lookup(k);
        }
        let mut cursor = segment.cursor();
        while let Ok(Some(_)) = cursor.next_entry() {}
        let _ = fs::remove_dir_all(&dir);
    }
}
