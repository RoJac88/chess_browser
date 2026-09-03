//! Sealed checkpoint for the append-heavy games pair (`games.ckp`).
//!
//! Per-record CRCs protect every stored game but say nothing about bytes
//! that were *lost* (a truncated tail) or about rot in regions no read path
//! decodes; whole-file verification exists only in `verify`. This module
//! closes the gap with a block-chained checkpoint: `games.ckp` records the
//! xxh3-64 of every fixed-size block of the sealed `games.dat` prefix plus
//! the sealed `games.idx` length.
//!
//! Invariants:
//!
//! * the checkpoint only ever claims a *prefix* — `dat_len`/`idx_len` are
//!   always ≤ the actual file lengths, so appends that have not been
//!   checkpointed yet (a crash between fsync and checkpoint update) leave a
//!   benign unsealed tail;
//! * every update path either installs fresh claims or removes the file
//!   entirely, so a present checkpoint never lies about the prefix;
//! * the file is recreatable state: any writer that finds it missing,
//!   unreadable or stale rebuilds it from scratch, and readers (queries,
//!   open paths) never touch it.
//!
//! Wire format (little-endian):
//!
//! ```text
//! magic        4 bytes   b"CBCK"
//! format       u32       = 1
//! dat_len      u64       sealed prefix length of games.dat
//! idx_len      u64       sealed length of games.idx
//! block_size   u32       = BLOCK_SIZE (informational, validated on read)
//! block_count  u32
//! blocks       u64 × n   xxh3-64 of each dat block (last block partial)
//! crc          u64       xxh3-64 over all preceding bytes
//! ```

use std::fs::{self, File};
use std::io::{BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use xxhash_rust::xxh3::{Xxh3, xxh3_64};

use crate::Result;

/// Size of one checkpointed block of `games.dat`.
pub(crate) const BLOCK_SIZE: u64 = 4 * 1024 * 1024;

const FILE_NAME: &str = "games.ckp";
const MAGIC: [u8; 4] = *b"CBCK";
const FORMAT: u32 = 1;
/// magic + format + dat_len + idx_len + block_size + block_count
const HEADER_LEN: usize = 4 + 4 + 8 + 8 + 4 + 4;

pub(crate) fn path(db_path: &Path) -> PathBuf {
    db_path.join(FILE_NAME)
}

/// A parsed checkpoint: the sealed-prefix claims for the games pair.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Checkpoint {
    pub dat_len: u64,
    pub idx_len: u64,
    /// xxh3-64 of each `BLOCK_SIZE` block of `games.dat[0..dat_len]`.
    pub blocks: Vec<u64>,
}

impl Checkpoint {
    fn encode(&self) -> Vec<u8> {
        let mut buf = Vec::with_capacity(HEADER_LEN + self.blocks.len() * 8 + 8);
        buf.extend_from_slice(&MAGIC);
        buf.extend_from_slice(&FORMAT.to_le_bytes());
        buf.extend_from_slice(&self.dat_len.to_le_bytes());
        buf.extend_from_slice(&self.idx_len.to_le_bytes());
        buf.extend_from_slice(&(BLOCK_SIZE as u32).to_le_bytes());
        let block_count =
            u32::try_from(self.blocks.len()).expect("block count fits in u32");
        buf.extend_from_slice(&block_count.to_le_bytes());
        for block in &self.blocks {
            buf.extend_from_slice(&block.to_le_bytes());
        }
        let crc = xxh3_64(&buf);
        buf.extend_from_slice(&crc.to_le_bytes());
        buf
    }

    fn decode(bytes: &[u8]) -> Result<Self> {
        if bytes.len() < HEADER_LEN + 8 || bytes[0..4] != MAGIC {
            return Err(unreadable("not a games.ckp checkpoint"));
        }
        let format = u32::from_le_bytes(bytes[4..8].try_into().unwrap());
        if format != FORMAT {
            return Err(unreadable(&format!("unsupported checkpoint format {format}")));
        }
        let dat_len = u64::from_le_bytes(bytes[8..16].try_into().unwrap());
        let idx_len = u64::from_le_bytes(bytes[16..24].try_into().unwrap());
        let block_size = u32::from_le_bytes(bytes[24..28].try_into().unwrap());
        let block_count = u32::from_le_bytes(bytes[28..HEADER_LEN].try_into().unwrap()) as usize;
        let body_len = HEADER_LEN + block_count * 8;
        if block_size as u64 != BLOCK_SIZE {
            return Err(unreadable(&format!(
                "unsupported checkpoint block size {block_size}"
            )));
        }
        if bytes.len() != body_len + 8 {
            return Err(unreadable("checkpoint length does not match its block count"));
        }
        let crc = u64::from_le_bytes(bytes[body_len..body_len + 8].try_into().unwrap());
        if xxh3_64(&bytes[..body_len]) != crc {
            return Err(unreadable("checkpoint failed its checksum (data is corrupted)"));
        }
        let mut blocks = Vec::with_capacity(block_count);
        for i in 0..block_count {
            let at = HEADER_LEN + i * 8;
            blocks.push(u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap()));
        }
        Ok(Self {
            dat_len,
            idx_len,
            blocks,
        })
    }
}

fn unreadable(why: &str) -> crate::ChessBrowserError {
    crate::ChessBrowserError::DatabaseCorrupt(format!("games.ckp is unreadable: {why}"))
}

/// Loads and parses the checkpoint. `Ok(None)` when the file is absent.
pub(crate) fn load(db_path: &Path) -> Result<Option<Checkpoint>> {
    let path = path(db_path);
    if !path.exists() {
        return Ok(None);
    }
    let bytes = fs::read(&path)?;
    Ok(Some(Checkpoint::decode(&bytes)?))
}

/// Removes the checkpoint, dropping every claim it makes. Used by recovery
/// paths whose binaries were truncated or replaced and by update paths that
/// failed midway: absence is always a safe state.
pub(crate) fn remove(db_path: &Path) {
    let _ = fs::remove_file(path(db_path));
}

/// Stores a fully computed set of claims. On any write failure the
/// checkpoint is removed instead of left stale.
fn store(db_path: &Path, checkpoint: &Checkpoint) {
    let bytes = checkpoint.encode();
    if crate::storage::atomic_write(&path(db_path), &bytes).is_err() {
        remove(db_path);
    }
}

/// Installs claims computed by a rewrite that streamed the new `games.dat`
/// through [`BlockHasher`]: `dat_len`/`block_checksums` describe the freshly
/// written file, `idx_len` its final index length. Best-effort.
pub(crate) fn store_claims(db_path: &Path, dat_len: u64, idx_len: u64, block_checksums: Vec<u64>) {
    store(
        db_path,
        &Checkpoint {
            dat_len,
            idx_len,
            blocks: block_checksums,
        },
    );
}

/// Computes the block checksums of `games.dat[0..dat_len]` from scratch.
fn hash_blocks(dat_path: &Path, dat_len: u64) -> Result<Vec<u64>> {
    let mut file = BufReader::new(File::open(dat_path)?);
    let mut blocks = Vec::with_capacity(dat_len.div_ceil(BLOCK_SIZE) as usize);
    let mut remaining = dat_len;
    while remaining > 0 {
        let take = remaining.min(BLOCK_SIZE) as usize;
        let mut hasher = Xxh3::new();
        let mut chunk = vec![0u8; take];
        file.read_exact(&mut chunk)?;
        hasher.update(&chunk);
        blocks.push(hasher.digest());
        remaining -= take as u64;
    }
    Ok(blocks)
}

/// Rebuilds the checkpoint from the current files (full streaming pass).
/// Used after rewrites that replace the games pair wholesale and whenever an
/// incremental update finds the existing checkpoint missing, unreadable or
/// stale. Best-effort: on failure the checkpoint is simply removed.
pub(crate) fn rebuild(db_path: &Path) {
    let result = (|| -> Result<()> {
        let dat_len = fs::metadata(db_path.join("games.dat"))?.len();
        let idx_len = fs::metadata(db_path.join("games.idx"))?.len();
        let blocks = hash_blocks(&db_path.join("games.dat"), dat_len)?;
        store(
            db_path,
            &Checkpoint {
                dat_len,
                idx_len,
                blocks,
            },
        );
        Ok(())
    })();
    if result.is_err() {
        remove(db_path);
    }
}

/// Updates the checkpoint after an append committed new bytes at the tail of
/// both files. Only the tail is re-hashed: blocks are file-offset aligned,
/// so at most one partial block plus the freshly written region is read.
/// A missing, unreadable or stale (claiming more than exists) checkpoint
/// falls back to a full rebuild. Best-effort: on failure the checkpoint is
/// removed rather than left stale.
pub(crate) fn extend_after_append(db_path: &Path) {
    let result = (|| -> Result<()> {
        let dat_path = db_path.join("games.dat");
        let dat_len = fs::metadata(&dat_path)?.len();
        let idx_len = fs::metadata(db_path.join("games.idx"))?.len();

        let existing = match load(db_path)? {
            // Claims beyond the actual file mean the pair was truncated
            // underneath us; the checkpoint cannot be extended, only rebuilt.
            Some(existing) if existing.dat_len <= dat_len => existing,
            Some(_) | None => {
                let blocks = hash_blocks(&dat_path, dat_len)?;
                store(
                    db_path,
                    &Checkpoint {
                        dat_len,
                        idx_len,
                        blocks,
                    },
                );
                return Ok(());
            }
        };

        // Recompute the last (possibly partial) block plus every new one.
        let keep = (existing.dat_len / BLOCK_SIZE) as usize;
        let mut blocks = existing.blocks[..keep.min(existing.blocks.len())].to_vec();
        let mut file = BufReader::new(File::open(&dat_path)?);
        file.seek(SeekFrom::Start(keep as u64 * BLOCK_SIZE))?;
        let mut remaining = dat_len - keep as u64 * BLOCK_SIZE;
        while remaining > 0 {
            let take = remaining.min(BLOCK_SIZE) as usize;
            let mut chunk = vec![0u8; take];
            file.read_exact(&mut chunk)?;
            let mut hasher = Xxh3::new();
            hasher.update(&chunk);
            blocks.push(hasher.digest());
            remaining -= take as u64;
        }

        store(
            db_path,
            &Checkpoint {
                dat_len,
                idx_len,
                blocks,
            },
        );
        Ok(())
    })();
    if result.is_err() {
        remove(db_path);
    }
}

/// Validates the checkpoint for `verify`. `hash_blocks` enables the
/// block-checksum pass (every `verify` depth above structure-only).
/// Missing files are unconditionally fine; claims beyond the actual file
/// lengths mean the pair shrank underneath the checkpoint.
pub(crate) fn check(db_path: &Path, hash_blocks: bool) -> Result<()> {
    let Some(checkpoint) = load(db_path)? else {
        return Ok(());
    };

    let dat_len = fs::metadata(db_path.join("games.dat"))?.len();
    let idx_len = fs::metadata(db_path.join("games.idx"))?.len();
    if checkpoint.dat_len > dat_len {
        return Err(crate::ChessBrowserError::DatabaseCorrupt(format!(
            "games.ckp seals {} bytes of games.dat but the file holds only {dat_len}",
            checkpoint.dat_len
        )));
    }
    if checkpoint.idx_len > idx_len {
        return Err(crate::ChessBrowserError::DatabaseCorrupt(format!(
            "games.ckp seals {} bytes of games.idx but the file holds only {idx_len}",
            checkpoint.idx_len
        )));
    }
    let expected_blocks = checkpoint.dat_len.div_ceil(BLOCK_SIZE) as usize;
    if checkpoint.blocks.len() != expected_blocks {
        return Err(unreadable(&format!(
            "checkpoint lists {} block(s) for a {}-byte prefix (expected {expected_blocks})",
            checkpoint.blocks.len(),
            checkpoint.dat_len
        )));
    }

    if hash_blocks {
        let mut file = BufReader::new(File::open(db_path.join("games.dat"))?);
        for (index, &expected) in checkpoint.blocks.iter().enumerate() {
            let take = ((checkpoint.dat_len - index as u64 * BLOCK_SIZE).min(BLOCK_SIZE)) as usize;
            let mut chunk = vec![0u8; take];
            file.read_exact(&mut chunk)?;
            let actual = {
                let mut hasher = Xxh3::new();
                hasher.update(&chunk);
                hasher.digest()
            };
            if actual != expected {
                return Err(crate::ChessBrowserError::DatabaseCorrupt(format!(
                    "games.dat block {} (offset {}) failed its checkpointed checksum",
                    index,
                    index as u64 * BLOCK_SIZE
                )));
            }
        }
    }
    Ok(())
}

/// Incremental block hasher for writers that stream a fresh `games.dat`
/// into a temp file (rewrites, purges): pass-through `Write` that emits one
/// xxh3-64 per completed `BLOCK_SIZE` block. `finish` closes the final
/// partial block, so the result describes exactly the bytes written.
pub(crate) struct BlockHasher<W: Write> {
    inner: W,
    hasher: Xxh3,
    filled: u64,
    blocks: Vec<u64>,
    written: u64,
}

impl<W: Write> BlockHasher<W> {
    pub(crate) fn new(inner: W) -> Self {
        Self {
            inner,
            hasher: Xxh3::new(),
            filled: 0,
            blocks: Vec::new(),
            written: 0,
        }
    }

    /// The wrapped writer, for fsyncing before the block list is taken.
    pub(crate) fn get_ref(&self) -> &W {
        &self.inner
    }

    /// Consumes the writer, returning `(bytes_written, block_checksums)`.
    pub(crate) fn finish(mut self) -> Result<(u64, Vec<u64>)> {
        if self.filled > 0 {
            self.blocks.push(self.hasher.digest());
        }
        Ok((self.written, self.blocks))
    }
}

impl<W: Write> Write for BlockHasher<W> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let mut consumed = 0usize;
        while consumed < buf.len() {
            let room = (BLOCK_SIZE - self.filled) as usize;
            let take = room.min(buf.len() - consumed);
            self.hasher.update(&buf[consumed..consumed + take]);
            self.inner.write_all(&buf[consumed..consumed + take])?;
            consumed += take;
            self.filled += take as u64;
            self.written += take as u64;
            if self.filled == BLOCK_SIZE {
                self.blocks.push(self.hasher.digest());
                self.hasher = Xxh3::new();
                self.filled = 0;
            }
        }
        Ok(consumed)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn temp_dir() -> PathBuf {
        static COUNTER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let dir = std::env::temp_dir().join("chess_browser_ckp_test");
        std::fs::create_dir_all(&dir).unwrap();
        let n = COUNTER.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let path = dir.join(format!("d_{n}"));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        path
    }

    /// Builds a fake games pair (header + payload bytes) of the given sizes.
    fn seed_pair(db_path: &Path, dat_payload: &[u8], idx_payload: &[u8]) {
        let mut dat = vec![0u8; 32];
        dat.extend_from_slice(dat_payload);
        fs::write(db_path.join("games.dat"), &dat).unwrap();
        let mut idx = vec![0u8; 32];
        idx.extend_from_slice(idx_payload);
        fs::write(db_path.join("games.idx"), &idx).unwrap();
    }

    #[test]
    fn missing_checkpoint_passes_checks() {
        let dir = temp_dir();
        seed_pair(&dir, b"payload", b"idx");
        assert!(check(&dir, true).is_ok());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn roundtrip_and_checksum_validation() {
        let dir = temp_dir();
        seed_pair(&dir, &[7u8; 1000], &[9u8; 24]);
        rebuild(&dir);

        let checkpoint = load(&dir).unwrap().unwrap();
        assert_eq!(checkpoint.dat_len, 1032);
        assert_eq!(checkpoint.idx_len, 56);
        assert_eq!(checkpoint.blocks.len(), 1);
        assert!(check(&dir, false).is_ok());
        assert!(check(&dir, true).is_ok());

        // Rot inside the sealed prefix must be caught by the block pass and
        // missed by the structure-only pass.
        let mut dat = fs::read(dir.join("games.dat")).unwrap();
        dat[500] ^= 0xFF;
        fs::write(dir.join("games.dat"), &dat).unwrap();
        assert!(check(&dir, false).is_ok());
        assert!(check(&dir, true).is_err());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupt_checkpoint_is_rejected() {
        let dir = temp_dir();
        seed_pair(&dir, b"payload", b"idx");
        rebuild(&dir);
        let path = path(&dir);
        let mut bytes = fs::read(&path).unwrap();
        bytes[8] ^= 0x01; // inside the CRC'd body
        fs::write(&path, &bytes).unwrap();
        assert!(check(&dir, true).is_err());
        assert!(load(&dir).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn stale_claims_are_detected() {
        let dir = temp_dir();
        seed_pair(&dir, &[1u8; 100], &[2u8; 24]);
        rebuild(&dir);
        // Truncate both files below their sealed lengths.
        let dat = fs::read(dir.join("games.dat")).unwrap();
        fs::write(dir.join("games.dat"), &dat[..40]).unwrap();
        let idx = fs::read(dir.join("games.idx")).unwrap();
        fs::write(dir.join("games.idx"), &idx[..32]).unwrap();
        let err = check(&dir, true).unwrap_err();
        assert!(err.to_string().contains("games.dat"));

        // extend_after_append treats the stale checkpoint as absent and
        // rebuilds claims that match the truncated pair.
        extend_after_append(&dir);
        assert!(check(&dir, true).is_ok());
        let checkpoint = load(&dir).unwrap().unwrap();
        assert_eq!(checkpoint.dat_len, 40);
        assert_eq!(checkpoint.idx_len, 32);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn extend_covers_only_new_tail() {
        let dir = temp_dir();
        seed_pair(&dir, &[1u8; 64], &[2u8; 24]);
        rebuild(&dir);

        // Append new tail bytes, then extend: the checkpoint must now cover
        // the whole file.
        let mut dat = fs::read(dir.join("games.dat")).unwrap();
        dat.extend_from_slice(&[3u8; 32]);
        fs::write(dir.join("games.dat"), &dat).unwrap();
        extend_after_append(&dir);
        assert!(check(&dir, true).is_ok());
        assert_eq!(load(&dir).unwrap().unwrap().dat_len, dat.len() as u64);

        // Rot in the previously unsealed tail is now caught.
        let last = dat.len() - 1;
        dat[last] ^= 0xFF;
        fs::write(dir.join("games.dat"), &dat).unwrap();
        assert!(check(&dir, true).is_err());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn block_hasher_matches_whole_file_hashing() {
        let dir = temp_dir();
        let payload: Vec<u8> = (0..(BLOCK_SIZE as usize + 123))
            .map(|i| (i % 251) as u8)
            .collect();

        // Stream the bytes through BlockHasher and compare against
        // independent per-block hashing of the same bytes.
        let mut sink: Vec<u8> = Vec::new();
        let mut hasher = BlockHasher::new(&mut sink);
        hasher.write_all(&payload).unwrap();
        let (written, blocks) = hasher.finish().unwrap();
        assert_eq!(written, payload.len() as u64);
        let expected: Vec<u64> = payload
            .chunks(BLOCK_SIZE as usize)
            .map(|chunk| {
                let mut h = Xxh3::new();
                h.update(chunk);
                h.digest()
            })
            .collect();
        assert_eq!(blocks, expected);
        assert_eq!(sink, payload);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn remove_drops_all_claims() {
        let dir = temp_dir();
        seed_pair(&dir, b"payload", b"idx");
        rebuild(&dir);
        assert!(path(&dir).exists());
        remove(&dir);
        assert!(!path(&dir).exists());
        assert!(check(&dir, true).is_ok());
        let _ = fs::remove_dir_all(&dir);
    }
}
