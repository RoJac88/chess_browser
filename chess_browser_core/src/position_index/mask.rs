//! Mask index segments (component version 2): one compressed game-id set
//! per piece-square key.
//!
//! A set splits game ids into chunks of 65,536 by their high 16 bits; each
//! chunk is stored as whichever container is smallest: a sorted array of
//! low halves (2 bytes per game), a 65,536-bit bitmap (8 KiB), or runs of
//! consecutive ids (4 bytes per run). Keys present in most games become
//! bitmaps or runs, about a bit per game instead of a byte.
//!
//! ```text
//! .idx  32-byte header, then one 24-byte entry per key, ascending:
//!       key u16 | reserved u16 | games u32 | offset u64 | length u64
//! .dat  32-byte header, then one block per key at its entry's offset:
//!       containers u32
//!       containers × (high u16 | kind u16 | games − 1 u16 | runs u16)
//!       container payloads, in directory order:
//!         array   games × u16, ascending
//!         bitmap  1024 × u64
//!         runs    runs × (start u16 | length − 1 u16), ascending
//! ```
//!
//! All integers are little-endian. Queries decode each matching block into
//! a [`MaskSet`], union the sets of all segments and intersect the keys.

use crate::{ChessBrowserError, Result};

/// Bytes per `.idx` entry.
pub(crate) const IDX_ENTRY_SIZE: usize = 24;

const WORDS: usize = 1024;
/// Largest chunk kept as an array in memory (Roaring's threshold: past it
/// a bitmap is smaller).
const ARRAY_MAX: usize = 4096;
const DIR_ENTRY_SIZE: usize = 8;

const KIND_ARRAY: u16 = 0;
const KIND_BITMAP: u16 = 1;
const KIND_RUNS: u16 = 2;

/// The ids of one 65,536-id chunk.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Chunk {
    /// Ascending low halves, at most [`ARRAY_MAX`] in a normalized set.
    Array(Vec<u16>),
    Bitmap(Box<[u64; WORDS]>),
}

impl Chunk {
    fn len(&self) -> usize {
        match self {
            Chunk::Array(lows) => lows.len(),
            Chunk::Bitmap(words) => words.iter().map(|w| w.count_ones() as usize).sum(),
        }
    }

    fn empty_bitmap() -> Box<[u64; WORDS]> {
        Box::new([0u64; WORDS])
    }

    fn to_bitmap(&self) -> Box<[u64; WORDS]> {
        match self {
            Chunk::Bitmap(words) => words.clone(),
            Chunk::Array(lows) => {
                let mut words = Self::empty_bitmap();
                for &low in lows {
                    words[usize::from(low >> 6)] |= 1 << (low & 63);
                }
                words
            }
        }
    }

    /// Turns a sparse bitmap back into an array.
    fn normalized(self) -> Self {
        if let Chunk::Bitmap(words) = &self
            && self.len() <= ARRAY_MAX
        {
            return Chunk::Array(bitmap_lows(words));
        }
        self
    }

    fn union(self, other: Chunk) -> Chunk {
        match (self, other) {
            (Chunk::Array(a), Chunk::Array(b)) => {
                let merged = merge_union(&a, &b);
                if merged.len() <= ARRAY_MAX {
                    Chunk::Array(merged)
                } else {
                    Chunk::Array(merged).promote()
                }
            }
            (Chunk::Bitmap(mut words), other) | (other, Chunk::Bitmap(mut words)) => {
                match other {
                    Chunk::Bitmap(b) => {
                        for (word, add) in words.iter_mut().zip(b.iter()) {
                            *word |= add;
                        }
                    }
                    Chunk::Array(lows) => {
                        for low in lows {
                            words[usize::from(low >> 6)] |= 1 << (low & 63);
                        }
                    }
                }
                Chunk::Bitmap(words)
            }
        }
    }

    fn promote(self) -> Chunk {
        Chunk::Bitmap(self.to_bitmap())
    }

    fn intersect(&self, other: &Chunk) -> Chunk {
        match (self, other) {
            (Chunk::Array(a), Chunk::Array(b)) => Chunk::Array(merge_intersection(a, b)),
            (Chunk::Array(lows), Chunk::Bitmap(words))
            | (Chunk::Bitmap(words), Chunk::Array(lows)) => Chunk::Array(
                lows.iter()
                    .copied()
                    .filter(|&low| words[usize::from(low >> 6)] & (1 << (low & 63)) != 0)
                    .collect(),
            ),
            (Chunk::Bitmap(a), Chunk::Bitmap(b)) => {
                let mut words = Self::empty_bitmap();
                for (word, (x, y)) in words.iter_mut().zip(a.iter().zip(b.iter())) {
                    *word = x & y;
                }
                Chunk::Bitmap(words).normalized()
            }
        }
    }

    fn remove(&mut self, low: u16) {
        match self {
            Chunk::Array(lows) => {
                if let Ok(at) = lows.binary_search(&low) {
                    lows.remove(at);
                }
            }
            Chunk::Bitmap(words) => words[usize::from(low >> 6)] &= !(1 << (low & 63)),
        }
    }

    fn push_ids(&self, high: u16, out: &mut Vec<u32>) {
        let base = u32::from(high) << 16;
        match self {
            Chunk::Array(lows) => out.extend(lows.iter().map(|&low| base | u32::from(low))),
            Chunk::Bitmap(words) => out.extend(
                bitmap_lows(words)
                    .into_iter()
                    .map(|low| base | u32::from(low)),
            ),
        }
    }

    /// `(start, length − 1)` runs of consecutive lows.
    fn runs(&self) -> Vec<(u16, u16)> {
        let mut runs: Vec<(u16, u16)> = Vec::new();
        let mut push = |low: u16| match runs.last_mut() {
            Some((start, extra)) if u32::from(*start) + u32::from(*extra) + 1 == u32::from(low) => {
                *extra += 1
            }
            _ => runs.push((low, 0)),
        };
        match self {
            Chunk::Array(lows) => lows.iter().copied().for_each(&mut push),
            Chunk::Bitmap(words) => bitmap_lows(words).into_iter().for_each(&mut push),
        }
        runs
    }

    /// Number of runs, without building them.
    fn run_count(&self) -> usize {
        match self {
            Chunk::Array(lows) => {
                lows.windows(2)
                    .filter(|pair| pair[1] != pair[0] + 1)
                    .count()
                    + usize::from(!lows.is_empty())
            }
            Chunk::Bitmap(words) => {
                let mut runs = 0usize;
                let mut carry = 0u64;
                for &word in words.iter() {
                    runs += (word & !((word << 1) | carry)).count_ones() as usize;
                    carry = word >> 63;
                }
                runs
            }
        }
    }
}

fn bitmap_lows(words: &[u64; WORDS]) -> Vec<u16> {
    let mut lows = Vec::new();
    for (index, &word) in words.iter().enumerate() {
        let mut rest = word;
        while rest != 0 {
            let bit = rest.trailing_zeros();
            lows.push((index as u16) << 6 | bit as u16);
            rest &= rest - 1;
        }
    }
    lows
}

fn merge_union(a: &[u16], b: &[u16]) -> Vec<u16> {
    let mut out = Vec::with_capacity(a.len() + b.len());
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        match a[i].cmp(&b[j]) {
            std::cmp::Ordering::Less => {
                out.push(a[i]);
                i += 1;
            }
            std::cmp::Ordering::Greater => {
                out.push(b[j]);
                j += 1;
            }
            std::cmp::Ordering::Equal => {
                out.push(a[i]);
                i += 1;
                j += 1;
            }
        }
    }
    out.extend_from_slice(&a[i..]);
    out.extend_from_slice(&b[j..]);
    out
}

fn merge_intersection(a: &[u16], b: &[u16]) -> Vec<u16> {
    let mut out = Vec::new();
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        match a[i].cmp(&b[j]) {
            std::cmp::Ordering::Less => i += 1,
            std::cmp::Ordering::Greater => j += 1,
            std::cmp::Ordering::Equal => {
                out.push(a[i]);
                i += 1;
                j += 1;
            }
        }
    }
    out
}

/// A set of game ids, chunked by their high 16 bits.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct MaskSet {
    /// Ascending by high half; no empty chunks.
    chunks: Vec<(u16, Chunk)>,
}

impl MaskSet {
    /// The set of `ids`, which must be ascending and duplicate-free.
    pub(crate) fn from_sorted(ids: &[u32]) -> Self {
        let mut chunks = Vec::new();
        let mut start = 0;
        while start < ids.len() {
            let high = (ids[start] >> 16) as u16;
            let mut end = start;
            while end < ids.len() && (ids[end] >> 16) as u16 == high {
                end += 1;
            }
            let lows: Vec<u16> = ids[start..end].iter().map(|&id| id as u16).collect();
            let chunk = if lows.len() <= ARRAY_MAX {
                Chunk::Array(lows)
            } else {
                Chunk::Array(lows).promote()
            };
            chunks.push((high, chunk));
            start = end;
        }
        Self { chunks }
    }

    pub(crate) fn len(&self) -> usize {
        self.chunks.iter().map(|(_, chunk)| chunk.len()).sum()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.chunks.is_empty()
    }

    /// The ids, ascending.
    pub(crate) fn to_vec(&self) -> Vec<u32> {
        let mut out = Vec::new();
        for (high, chunk) in &self.chunks {
            chunk.push_ids(*high, &mut out);
        }
        out
    }

    pub(crate) fn remove(&mut self, id: u32) {
        let high = (id >> 16) as u16;
        if let Ok(at) = self.chunks.binary_search_by_key(&high, |(h, _)| *h) {
            self.chunks[at].1.remove(id as u16);
            if self.chunks[at].1.len() == 0 {
                self.chunks.remove(at);
            }
        }
    }

    pub(crate) fn union_with(&mut self, other: MaskSet) {
        let mut merged = Vec::with_capacity(self.chunks.len().max(other.chunks.len()));
        let mut left = std::mem::take(&mut self.chunks).into_iter().peekable();
        let mut right = other.chunks.into_iter().peekable();
        loop {
            let take_left = match (left.peek(), right.peek()) {
                (None, None) => break,
                (Some(_), None) => true,
                (None, Some(_)) => false,
                (Some((a, _)), Some((b, _))) if a == b => {
                    let (high, x) = left.next().unwrap();
                    let (_, y) = right.next().unwrap();
                    merged.push((high, x.union(y)));
                    continue;
                }
                (Some((a, _)), Some((b, _))) => a < b,
            };
            merged.push(if take_left { left.next() } else { right.next() }.unwrap());
        }
        self.chunks = merged;
    }

    pub(crate) fn intersect_with(&mut self, other: &MaskSet) {
        let mut kept = Vec::new();
        let mut theirs = other.chunks.iter().peekable();
        for (high, chunk) in std::mem::take(&mut self.chunks) {
            while theirs.peek().is_some_and(|(h, _)| *h < high) {
                theirs.next();
            }
            if let Some((_, other_chunk)) = theirs.peek().filter(|(h, _)| *h == high) {
                let common = chunk.intersect(other_chunk);
                if common.len() > 0 {
                    kept.push((high, common));
                }
            }
        }
        self.chunks = kept;
    }

    /// Appends this set's block (see the module docs) to `out`.
    pub(crate) fn encode(&self, out: &mut Vec<u8>) {
        /// A container's kind, contents and (for runs) its run list,
        /// written after the whole directory.
        type Payload<'a> = (u16, &'a Chunk, Vec<(u16, u16)>);
        out.extend_from_slice(&(self.chunks.len() as u32).to_le_bytes());
        let mut payloads: Vec<Payload<'_>> = Vec::with_capacity(self.chunks.len());
        for (high, chunk) in &self.chunks {
            let games = chunk.len();
            let runs = chunk.run_count();
            let array_bytes = 2 * games;
            let run_bytes = 4 * runs;
            let kind = if run_bytes < array_bytes.min(8192) {
                KIND_RUNS
            } else if array_bytes <= 8192 {
                KIND_ARRAY
            } else {
                KIND_BITMAP
            };
            out.extend_from_slice(&high.to_le_bytes());
            out.extend_from_slice(&kind.to_le_bytes());
            out.extend_from_slice(&((games - 1) as u16).to_le_bytes());
            let run_list = if kind == KIND_RUNS {
                chunk.runs()
            } else {
                Vec::new()
            };
            out.extend_from_slice(&(run_list.len() as u16).to_le_bytes());
            payloads.push((kind, chunk, run_list));
        }
        for (kind, chunk, runs) in payloads {
            match kind {
                KIND_RUNS => {
                    for (start, extra) in runs {
                        out.extend_from_slice(&start.to_le_bytes());
                        out.extend_from_slice(&extra.to_le_bytes());
                    }
                }
                KIND_ARRAY => match chunk {
                    Chunk::Array(lows) => lows
                        .iter()
                        .for_each(|low| out.extend_from_slice(&low.to_le_bytes())),
                    Chunk::Bitmap(words) => bitmap_lows(words)
                        .iter()
                        .for_each(|low| out.extend_from_slice(&low.to_le_bytes())),
                },
                _ => chunk
                    .to_bitmap()
                    .iter()
                    .for_each(|word| out.extend_from_slice(&word.to_le_bytes())),
            }
        }
    }

    /// Decodes one block; `context` names it in errors.
    pub(crate) fn decode(block: &[u8], context: &dyn Fn() -> String) -> Result<Self> {
        let corrupt =
            |what: &str| ChessBrowserError::DatabaseCorrupt(format!("{}: {what}", context()));
        let u16_at = |bytes: &[u8], at: usize| u16::from_le_bytes([bytes[at], bytes[at + 1]]);
        let count = block
            .get(..4)
            .map(|b| u32::from_le_bytes(b.try_into().unwrap()) as usize)
            .ok_or_else(|| corrupt("mask block is cut short"))?;
        let dir_end = count
            .checked_mul(DIR_ENTRY_SIZE)
            .and_then(|n| n.checked_add(4))
            .filter(|&end| end <= block.len())
            .ok_or_else(|| corrupt("mask block directory is cut short"))?;
        let mut chunks = Vec::with_capacity(count);
        let mut at = dir_end;
        let mut previous_high: Option<u16> = None;
        for entry in block[4..dir_end].as_chunks::<DIR_ENTRY_SIZE>().0 {
            let high = u16_at(entry, 0);
            let kind = u16_at(entry, 2);
            let games = usize::from(u16_at(entry, 4)) + 1;
            let runs = usize::from(u16_at(entry, 6));
            if previous_high.is_some_and(|p| p >= high) {
                return Err(corrupt("mask containers are out of order"));
            }
            previous_high = Some(high);
            let size = match kind {
                KIND_ARRAY => 2 * games,
                KIND_BITMAP => 8 * WORDS,
                KIND_RUNS => 4 * runs,
                other => return Err(corrupt(&format!("unknown mask container kind {other}"))),
            };
            let payload = block
                .get(at..at + size)
                .ok_or_else(|| corrupt("mask container is cut short"))?;
            at += size;
            let chunk = match kind {
                KIND_ARRAY => {
                    let lows: Vec<u16> = (0..games).map(|i| u16_at(payload, 2 * i)).collect();
                    if lows.windows(2).any(|pair| pair[0] >= pair[1]) {
                        return Err(corrupt("mask array container is not ascending"));
                    }
                    if games <= ARRAY_MAX {
                        Chunk::Array(lows)
                    } else {
                        Chunk::Array(lows).promote()
                    }
                }
                KIND_BITMAP => {
                    let mut words = Chunk::empty_bitmap();
                    for (i, word) in words.iter_mut().enumerate() {
                        *word = u64::from_le_bytes(payload[8 * i..8 * i + 8].try_into().unwrap());
                    }
                    Chunk::Bitmap(words).normalized()
                }
                _ => {
                    let mut words = Chunk::empty_bitmap();
                    let mut total = 0usize;
                    let mut floor = 0u32;
                    for i in 0..runs {
                        let start = u32::from(u16_at(payload, 4 * i));
                        let end = start + u32::from(u16_at(payload, 4 * i + 2));
                        if start < floor || end > 0xFFFF {
                            return Err(corrupt("mask run container is malformed"));
                        }
                        for low in start..=end {
                            words[(low >> 6) as usize] |= 1 << (low & 63);
                        }
                        total += (end - start + 1) as usize;
                        floor = end + 2;
                    }
                    if total != games {
                        return Err(corrupt("mask run container miscounts its games"));
                    }
                    Chunk::Bitmap(words).normalized()
                }
            };
            if chunk.len() != games {
                return Err(corrupt("mask container miscounts its games"));
            }
            chunks.push((high, chunk));
        }
        if at != block.len() {
            return Err(corrupt("mask block has trailing bytes"));
        }
        Ok(Self { chunks })
    }
}

/// Encodes one `.idx` entry.
pub(crate) fn idx_entry(key: u16, games: u32, offset: u64, length: u64) -> [u8; IDX_ENTRY_SIZE] {
    let mut entry = [0u8; IDX_ENTRY_SIZE];
    entry[0..2].copy_from_slice(&key.to_le_bytes());
    entry[4..8].copy_from_slice(&games.to_le_bytes());
    entry[8..16].copy_from_slice(&offset.to_le_bytes());
    entry[16..24].copy_from_slice(&length.to_le_bytes());
    entry
}

/// A decoded `.idx` entry.
#[derive(Clone, Copy, Debug)]
pub(crate) struct IdxEntry {
    pub key: u16,
    pub offset: u64,
    pub length: u64,
}

pub(crate) fn parse_idx_entry(entry: &[u8; IDX_ENTRY_SIZE]) -> IdxEntry {
    IdxEntry {
        key: u16::from_le_bytes([entry[0], entry[1]]),
        offset: u64::from_le_bytes(entry[8..16].try_into().unwrap()),
        length: u64::from_le_bytes(entry[16..24].try_into().unwrap()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn roundtrip(set: &MaskSet) -> MaskSet {
        let mut block = Vec::new();
        set.encode(&mut block);
        MaskSet::decode(&block, &|| "test".into()).unwrap()
    }

    fn lcg(seed: &mut u64) -> u32 {
        *seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (*seed >> 33) as u32
    }

    fn sample(density: u32, range: u32, seed: u64) -> Vec<u32> {
        let mut state = seed;
        (0..range)
            .filter(|_| lcg(&mut state) % 1000 < density)
            .collect()
    }

    #[test]
    fn every_container_kind_roundtrips() {
        // Sparse (arrays), dense (bitmaps), a solid range (runs), and an
        // id past 2^31.
        let mut ids = sample(5, 300_000, 1);
        ids.extend(sample(600, 200_000, 2).into_iter().map(|id| id + 300_000));
        ids.extend(600_000..700_000);
        ids.push(u32::MAX - 3);
        ids.sort_unstable();
        ids.dedup();
        let set = MaskSet::from_sorted(&ids);
        assert_eq!(set.len(), ids.len());
        assert_eq!(set.to_vec(), ids);
        assert_eq!(roundtrip(&set), set);
        assert_eq!(roundtrip(&set).to_vec(), ids);

        let mut block = Vec::new();
        set.encode(&mut block);
        let kinds: Vec<u16> = block[4..4 + 8 * set.chunks.len()]
            .as_chunks::<8>()
            .0
            .iter()
            .map(|e| u16::from_le_bytes([e[2], e[3]]))
            .collect();
        for kind in [KIND_ARRAY, KIND_BITMAP, KIND_RUNS] {
            assert!(kinds.contains(&kind), "{kinds:?}");
        }
        // A solid chunk costs one run.
        let solid = MaskSet::from_sorted(&(65_536..131_072).collect::<Vec<_>>());
        let mut block = Vec::new();
        solid.encode(&mut block);
        assert_eq!(block.len(), 4 + 8 + 4);
        assert_eq!(roundtrip(&solid).len(), 65_536);
    }

    #[test]
    fn set_algebra_matches_plain_sets() {
        use std::collections::BTreeSet;
        for (da, db) in [(3, 900), (500, 700), (80, 80), (999, 2)] {
            let a = sample(da, 400_000, 7);
            let b = sample(db, 400_000, 11);
            let (sa, sb): (BTreeSet<u32>, BTreeSet<u32>) =
                (a.iter().copied().collect(), b.iter().copied().collect());

            let mut union = MaskSet::from_sorted(&a);
            union.union_with(MaskSet::from_sorted(&b));
            assert_eq!(union.to_vec(), sa.union(&sb).copied().collect::<Vec<_>>());
            assert_eq!(roundtrip(&union).to_vec(), union.to_vec());

            let mut common = MaskSet::from_sorted(&a);
            common.intersect_with(&MaskSet::from_sorted(&b));
            assert_eq!(
                common.to_vec(),
                sa.intersection(&sb).copied().collect::<Vec<_>>()
            );

            let mut removed = MaskSet::from_sorted(&a);
            for id in b.iter().step_by(3) {
                removed.remove(*id);
            }
            let removed_ids: BTreeSet<u32> = b.iter().step_by(3).copied().collect();
            assert_eq!(
                removed.to_vec(),
                sa.difference(&removed_ids).copied().collect::<Vec<_>>()
            );
        }
        let mut empty = MaskSet::from_sorted(&[1, 2, 3]);
        empty.intersect_with(&MaskSet::from_sorted(&[70_000]));
        assert!(empty.is_empty());
        assert_eq!(roundtrip(&MaskSet::default()), MaskSet::default());
    }

    #[test]
    fn malformed_blocks_are_rejected() {
        let set = MaskSet::from_sorted(&[1, 5, 9, 70_000]);
        let mut block = Vec::new();
        set.encode(&mut block);
        let decode = |bytes: &[u8]| MaskSet::decode(bytes, &|| "seg".into());
        assert!(decode(&block[..block.len() - 1]).is_err());
        let mut extra = block.clone();
        extra.push(0);
        assert!(decode(&extra).is_err());
        let mut bad_kind = block.clone();
        bad_kind[6] = 9;
        assert!(decode(&bad_kind).is_err());
        let mut unsorted = block.clone();
        let payload = 4 + 8 * 2;
        unsorted.swap(payload, payload + 2);
        unsorted.swap(payload + 1, payload + 3);
        assert!(decode(&unsorted).is_err());
    }
}
