use std::collections::{HashMap, HashSet};
use std::fs::{File, OpenOptions};
use std::io::{BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use xxhash_rust::xxh3::{Xxh3, xxh3_64};

use crate::{
    ChessBrowserError, Result,
    format::{self, Header},
    pgn::GameMove,
    types::CbdbGameId,
};

/// `games.idx` entry: data offset + identity hash + CRC over both.
/// The record flag bit marking a zstd-compressed payload; shared with the
/// maintenance stats scanner.
pub(crate) fn record_flag_zstd() -> u8 {
    record::FLAG_ZSTD
}

pub(crate) const IDX_ENTRY_SIZE: u64 = 24;
const IDX_ENTRY_FIXED: usize = 16; // offset + hash, covered by the entry CRC

/// Default zstd level used for game records: biased toward read speed while
/// still shrinking typical UCI/FEN payloads to a fraction of their raw size.
/// Imports may override it per run (see `IngestOptions`); the chosen level is
/// not persisted — each record only carries a "compressed" flag, so mixed
/// levels in one database remain valid forever.
pub(crate) const DEFAULT_ZSTD_LEVEL: i32 = 3;
/// Records below this size are stored raw; compression overhead would eat
/// the gains on tiny payloads.
const COMPRESS_THRESHOLD: usize = 256;

/// Wire format of one game record.
///
/// ```text
/// game_id u32 | flags u8 | fen_len u16 | move_count u16
/// payload_len u32 | stored_len u32 | crc xxh3-64 u64 | payload[stored_len]
/// ```
///
/// The payload keeps the v3-era body layout — FEN bytes followed by
/// length-prefixed UCI moves — optionally zstd-compressed as one unit
/// (`flags` bit 0). The CRC covers every preceding field plus the stored
/// payload bytes, so silent bit rot surfaces as a typed corruption error at
/// read time instead of garbage moves.
mod record {
    pub(super) const FLAG_ZSTD: u8 = 1;
    /// id + flags + fen_len + move_count + payload_len + stored_len + crc
    pub(super) const FIXED_PREFIX: usize = 4 + 1 + 2 + 2 + 4 + 4 + 8;
}

fn compress_payload(payload: &[u8], level: i32) -> Option<Vec<u8>> {
    if payload.len() < COMPRESS_THRESHOLD {
        return None;
    }
    let compressed = zstd::bulk::compress(payload, level).ok()?;
    (compressed.len() < payload.len()).then_some(compressed)
}

/// Appends the wire bytes of one game record to `buf`, choosing compression
/// when it actually shrinks the payload.
fn encode_record(
    buf: &mut Vec<u8>,
    id: CbdbGameId,
    initial_fen: &str,
    moves: &[String],
    compression_level: i32,
) {
    buf.clear();
    let mut payload = Vec::with_capacity(initial_fen.len() + moves.len() * 6);
    payload.extend_from_slice(initial_fen.as_bytes());
    for m in moves {
        let bytes = m.as_bytes();
        payload.push(bytes.len() as u8);
        payload.extend_from_slice(bytes);
    }

    let compressed = compress_payload(&payload, compression_level);
    let flag = if compressed.is_some() {
        record::FLAG_ZSTD
    } else {
        0
    };
    let body: &[u8] = compressed.as_deref().unwrap_or(&payload);

    let prefix_start = buf.len();
    buf.extend_from_slice(&id.0.to_le_bytes());
    buf.push(flag);
    buf.extend_from_slice(&(initial_fen.len() as u16).to_le_bytes());
    buf.extend_from_slice(&(moves.len() as u16).to_le_bytes());
    buf.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    buf.extend_from_slice(&(body.len() as u32).to_le_bytes());
    // CRC over the fixed fields (excluding the CRC slot itself) plus the
    // stored payload, streamed exactly like decode_record re-hashes them.
    let mut crc_state = Xxh3::new();
    crc_state.update(&buf[prefix_start..]);
    crc_state.update(body);
    let crc = crc_state.digest();
    buf.extend_from_slice(&crc.to_le_bytes());
    buf.extend_from_slice(body);
}

/// Decodes one record from `reader`, validating its CRC and decompressing as
/// needed. Returns `Ok(None)` on a clean end-of-stream (nothing left to
/// read); a record whose payload is shorter than its header claims is
/// corruption, not end-of-stream. `context` names the record in corruption
/// errors (e.g. the game id or stream position that produced it).
fn decode_record<R: Read>(
    data: &mut R,
    context: &str,
) -> Result<Option<(CbdbGameId, String, Vec<String>)>> {
    let mut prefix = [0u8; record::FIXED_PREFIX];
    match data.read_exact(&mut prefix) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(e.into()),
    }

    let id = CbdbGameId(u32::from_le_bytes(prefix[0..4].try_into().unwrap()));
    let flag = prefix[4];
    let fen_len = u16::from_le_bytes(prefix[5..7].try_into().unwrap()) as usize;
    let move_count = u16::from_le_bytes(prefix[7..9].try_into().unwrap()) as usize;
    let payload_len = u32::from_le_bytes(prefix[9..13].try_into().unwrap()) as usize;
    let stored_len = u32::from_le_bytes(prefix[13..17].try_into().unwrap()) as usize;
    let expected_crc = u64::from_le_bytes(prefix[17..25].try_into().unwrap());

    if flag & !record::FLAG_ZSTD != 0 {
        return Err(crate::ChessBrowserError::DatabaseCorrupt(format!(
            "{context}: unknown record flags {flag:#04x}"
        )));
    }

    let mut stored = vec![0u8; stored_len];
    data.read_exact(&mut stored)?;

    // CRC covers the fixed fields (minus the CRC slot) plus stored payload,
    // exactly like encode_record computed it.
    let mut crc_state = Xxh3::new();
    crc_state.update(&prefix[..record::FIXED_PREFIX - 8]);
    crc_state.update(&stored);
    if crc_state.digest() != expected_crc {
        return Err(crate::ChessBrowserError::DatabaseCorrupt(format!(
            "{context}: record checksum mismatch (data is corrupted)"
        )));
    }

    let payload = if flag & record::FLAG_ZSTD != 0 {
        zstd::bulk::decompress(&stored, payload_len).map_err(|e| {
            crate::ChessBrowserError::DatabaseCorrupt(format!(
                "{context}: decompression failed: {e}"
            ))
        })?
    } else {
        if stored_len != payload_len {
            return Err(crate::ChessBrowserError::DatabaseCorrupt(format!(
                "{context}: uncompressed record has mismatched lengths"
            )));
        }
        stored
    };

    if payload.len() < fen_len {
        return Err(crate::ChessBrowserError::DatabaseCorrupt(format!(
            "{context}: record payload shorter than its FEN"
        )));
    }

    let initial_fen = String::from_utf8(payload[..fen_len].to_vec())?;
    let mut cursor = &payload[fen_len..];
    let mut moves = Vec::with_capacity(move_count);
    for _ in 0..move_count {
        if cursor.is_empty() {
            return Err(crate::ChessBrowserError::DatabaseCorrupt(format!(
                "{context}: truncated move table"
            )));
        }
        let len = cursor[0] as usize;
        cursor = &cursor[1..];
        if cursor.len() < len {
            return Err(crate::ChessBrowserError::DatabaseCorrupt(format!(
                "{context}: truncated move bytes"
            )));
        }
        moves.push(String::from_utf8(cursor[..len].to_vec())?);
        cursor = &cursor[len..];
    }

    Ok(Some((id, initial_fen, moves)))
}

/// Builds a 24-byte `games.idx` entry with its CRC.
fn encode_idx_entry(offset: u64, hash: u64) -> [u8; IDX_ENTRY_SIZE as usize] {
    let mut entry = [0u8; IDX_ENTRY_SIZE as usize];
    entry[0..8].copy_from_slice(&offset.to_le_bytes());
    entry[8..16].copy_from_slice(&hash.to_le_bytes());
    let crc = xxh3_64(&entry[..IDX_ENTRY_FIXED]);
    entry[16..24].copy_from_slice(&crc.to_le_bytes());
    entry
}

/// Parses a `games.idx` entry, verifying its CRC. Returns `(offset, hash)`.
fn decode_idx_entry(entry: &[u8], slot: usize) -> Result<(u64, u64)> {
    let fixed = &entry[..IDX_ENTRY_FIXED];
    let stored_crc = u64::from_le_bytes(entry[16..24].try_into().unwrap());
    if xxh3_64(fixed) != stored_crc {
        return Err(crate::ChessBrowserError::DatabaseCorrupt(format!(
            "games.idx entry {slot} failed its checksum (data is corrupted)"
        )));
    }
    let offset = u64::from_le_bytes(fixed[0..8].try_into().unwrap());
    let hash = u64::from_le_bytes(fixed[8..16].try_into().unwrap());
    Ok((offset, hash))
}

/// Loads the identity hash → game ids map straight from a `games.idx` file,
/// without opening the database or taking any lock. Used by import
/// deduplication and the ingested-file presence analysis, which must work on
/// databases that are currently open (and write-locked) elsewhere.
pub(crate) fn read_hash_ids_from_path(idx_path: &Path) -> Result<HashMap<u64, Vec<CbdbGameId>>> {
    let idx_file = File::open(idx_path)?;
    let count = Storage::idx_entry_count(idx_file.metadata()?.len());
    let mut idx_file = BufReader::new(idx_file);
    idx_file.seek(SeekFrom::Start(format::HEADER_SIZE as u64))?;
    let mut hashes = HashMap::new();
    hashes.reserve(count as usize);

    for slot in 0..count as usize {
        let mut entry = [0u8; IDX_ENTRY_SIZE as usize];
        idx_file.read_exact(&mut entry)?;
        let (_, hash) = decode_idx_entry(&entry, slot)?;
        hashes
            .entry(hash)
            .or_insert_with(Vec::new)
            .push(CbdbGameId(slot as u32));
    }

    Ok(hashes)
}

/// Domain-separation seed for cbdb source digests. The `ingested_files`
/// registry and the attribution ledger share one `u64` hash namespace with
/// PGN/CBH file-byte hashes; this distinct seed keeps a digest of game
/// identities from ever colliding with a byte hash by construction.
pub const CBDB_SOURCE_DIGEST_SEED: u64 = 0x6A09_E667_BB67_AE85;

/// Content digest of a cbdb database's *game set*: xxh3-64 (seeded) over the
/// sorted unique identity hashes of every record in `games.idx`. Unlike a
/// byte hash of `games.dat`, this survives vacuum, reindex and migration, and
/// two copies of the same database digest identically — so re-importing a
/// renamed or copied source is still recognized as the same content. Costs
/// one `games.idx` read (~24 bytes per game), no `games.dat` pass and no
/// lock, so it is safe on databases open (even write-locked) elsewhere.
pub fn source_digest_from_path(db_path: &Path) -> Result<u64> {
    let idx_file = File::open(db_path.join("games.idx"))?;
    let count = Storage::idx_entry_count(idx_file.metadata()?.len());
    let mut idx_file = BufReader::new(idx_file);
    idx_file.seek(SeekFrom::Start(format::HEADER_SIZE as u64))?;

    let mut hashes = HashSet::with_capacity(count as usize);
    for slot in 0..count as usize {
        let mut entry = [0u8; IDX_ENTRY_SIZE as usize];
        idx_file.read_exact(&mut entry)?;
        let (_, hash) = decode_idx_entry(&entry, slot)?;
        hashes.insert(hash);
    }

    let mut sorted: Vec<u64> = hashes.into_iter().collect();
    sorted.sort_unstable();
    let bytes: Vec<u8> = sorted.iter().flat_map(|h| h.to_le_bytes()).collect();
    Ok(xxhash_rust::xxh3::xxh3_64_with_seed(
        &bytes,
        CBDB_SOURCE_DIGEST_SEED,
    ))
}

/// Identity hashes of the given game ids, read straight from `games.idx`
/// (no lock, no `games.dat` access). Restricting to resolved — i.e. live —
/// ids keeps source-side soft-deleted or edited-away records from blocking
/// an "already imported" skip that is legitimately due.
pub fn identity_hashes_for_ids(db_path: &Path, ids: &[u32]) -> Result<HashSet<u64>> {
    let mut wanted: HashSet<u32> = ids.iter().copied().collect();
    let idx_file = File::open(db_path.join("games.idx"))?;
    let count = Storage::idx_entry_count(idx_file.metadata()?.len());
    let mut idx_file = BufReader::new(idx_file);
    idx_file.seek(SeekFrom::Start(format::HEADER_SIZE as u64))?;

    let mut hashes = HashSet::with_capacity(wanted.len());
    for slot in 0..count as usize {
        if wanted.is_empty() {
            break;
        }
        let mut entry = [0u8; IDX_ENTRY_SIZE as usize];
        idx_file.read_exact(&mut entry)?;
        let (_, hash) = decode_idx_entry(&entry, slot)?;
        if wanted.remove(&(slot as u32)) {
            hashes.insert(hash);
        }
    }

    Ok(hashes)
}

/// One decoded record's wire size, for migration passes that must rebuild
/// offsets without re-encoding. The decoded fields are intentionally
/// discarded by the caller; decoding validates the CRC along the way.
pub(crate) struct MigrationRecord {
    #[allow(dead_code)]
    pub id: CbdbGameId,
    #[allow(dead_code)]
    pub fen: String,
    #[allow(dead_code)]
    pub moves: Vec<String>,
    pub size: u64,
}

/// Decodes one record and reports its encoded byte size.
pub(crate) fn read_record_for_migration<R: Read + Seek>(
    r: &mut R,
) -> Result<Option<MigrationRecord>> {
    let start = r.stream_position()?;
    let context = format!("game record at offset {start}");
    match decode_record(r, &context)? {
        None => Ok(None),
        Some((id, fen, moves)) => {
            let end = r.stream_position()?;
            Ok(Some(MigrationRecord {
                id,
                fen,
                moves,
                size: end - start,
            }))
        }
    }
}

/// Encodes one record into `w`, returning the bytes written.
pub(crate) fn write_record_for_migration<W: Write>(
    w: &mut W,
    id: CbdbGameId,
    fen: &str,
    moves: &[String],
) -> Result<u64> {
    let mut buf = Vec::new();
    encode_record(&mut buf, id, fen, moves, DEFAULT_ZSTD_LEVEL);
    w.write_all(&buf)?;
    Ok(buf.len() as u64)
}

pub struct Storage {
    data_path: PathBuf,
    idx_path: PathBuf,
}

#[derive(Debug)]
pub struct StoredGame {
    pub id: CbdbGameId,
    pub game_hash: u64,
    pub initial_fen: String,
    pub moves: Vec<String>,
}

/// What [`Storage::rewrite_pair`] should write for a stored game.
///
/// - `Drop` removes the game.
/// - `KeepRenumbered` keeps the game's stored record under the next
///   sequential survivor id (used by purge). Its bytes are copied as they
///   are; only a changed id is patched (with its CRC).
/// - `Replace` writes new content under an explicit id (used by single-game
///   edits), encoded at the rewrite's compression level.
enum RewriteAction<'a> {
    Drop,
    KeepRenumbered,
    Replace {
        id: CbdbGameId,
        initial_fen: &'a str,
        moves: &'a [String],
        game_hash: u64,
    },
}

impl Storage {
    pub fn open(db_path: &Path) -> Result<Self> {
        let data_path = db_path.join("games.dat");
        let idx_path = db_path.join("games.idx");

        if data_path.exists() {
            let mut f = File::open(&data_path)?;
            Self::check_data_header(&mut f)?;
        } else {
            let mut f = File::create(&data_path)?;
            Self::write_data_header(&mut f)?;
        }

        if idx_path.exists() {
            let mut f = File::open(&idx_path)?;
            Self::check_idx_header(&mut f)?;
        } else {
            let mut f = File::create(&idx_path)?;
            Self::write_idx_header(&mut f)?;
        }

        Ok(Self { data_path, idx_path })
    }

    pub fn open_existing(db_path: &Path) -> Result<Self> {
        let data_path = db_path.join("games.dat");
        let idx_path = db_path.join("games.idx");
        let mut data = File::open(&data_path)?;
        Self::check_data_header(&mut data)?;
        let mut idx = File::open(&idx_path)?;
        Self::check_idx_header(&mut idx)?;
        Ok(Self { data_path, idx_path })
    }

    fn check_data_header(f: &mut File) -> Result<()> {
        match format::peek_header(f)? {
            format::RawHeader::Current(header) => {
                if header.component_id != format::component::STORAGE_DATA {
                    return Err(crate::ChessBrowserError::InvalidFormat(
                        "games.dat carries the wrong component id".into(),
                    ));
                }
                header.ensure_current()
            }
            format::RawHeader::Legacy { version } => Err(Self::legacy_version_error(version)),
        }
    }

    fn check_idx_header(f: &mut File) -> Result<()> {
        // Current databases always carry the component header; a header-less
        // or empty index means a legacy database that must migrate first.
        if f.metadata()?.len() == 0 {
            return Err(Self::legacy_version_error(format::LEGACY_MAX_VERSION));
        }
        match format::peek_header(f)? {
            format::RawHeader::Current(header) => {
                if header.component_id != format::component::STORAGE_INDEX {
                    return Err(crate::ChessBrowserError::InvalidFormat(
                        "games.idx carries the wrong component id".into(),
                    ));
                }
                header.ensure_current()
            }
            format::RawHeader::Legacy { .. } => {
                Err(Self::legacy_version_error(format::LEGACY_MAX_VERSION))
            }
        }
    }

    /// Actionable error for databases written before the component-header
    /// era: they must go through `migrate` first.
    fn legacy_version_error(version: u16) -> crate::ChessBrowserError {
        ChessBrowserError::IncompatibleVersion {
            found: version,
            supported: format::CURRENT_VERSION,
        }
    }
    fn write_data_header(f: &mut impl Write) -> Result<()> {
        f.write_all(&Header::new(format::component::STORAGE_DATA).encode())?;
        f.flush()?;
        Ok(())
    }

    fn write_idx_header(f: &mut impl Write) -> Result<()> {
        f.write_all(&Header::new(format::component::STORAGE_INDEX).encode())?;
        f.flush()?;
        Ok(())
    }

    /// Number of index entries, accounting for the component header.
    pub(crate) fn idx_entry_count(idx_len: u64) -> u64 {
        idx_len.saturating_sub(format::HEADER_SIZE as u64) / IDX_ENTRY_SIZE
    }

    /// Loads the identity hash and game ID for every stored record without
    /// decoding the variable-size game data. This is used by import deduplication.
    pub fn read_hash_ids(&self) -> Result<HashMap<u64, Vec<CbdbGameId>>> {
        read_hash_ids_from_path(&self.idx_path)
    }

    pub fn game_count(&self) -> Result<u32> {
        let idx_file = File::open(&self.idx_path)?;
        let len = idx_file.metadata()?.len();
        Ok(Self::idx_entry_count(len) as u32)
    }

    /// Single-shot existence check without a long-lived cache. The dedup
    /// fast-path for imports lives in `Database::hash_to_ids`; this helper
    /// remains for small test/maintenance callers that hold only a `Storage`.
    #[allow(dead_code)] // used in tests and maintenance callers; imports use Database::has_game
    pub fn has_game(&self, game_hash: u64) -> Result<bool> {
        Ok(self.read_hash_ids()?.contains_key(&game_hash))
    }

    pub fn begin_append(&mut self) -> Result<StorageAppender<'_>> {
        self.begin_append_with_compression(DEFAULT_ZSTD_LEVEL)
    }

    /// Like [`Self::begin_append`] but compresses this run's records at the
    /// given zstd level (see `IngestOptions::compression_level`).
    pub fn begin_append_with_compression(&mut self, compression_level: i32) -> Result<StorageAppender<'_>> {
        let data_file = BufWriter::new(OpenOptions::new().append(true).open(&self.data_path)?);
        let idx_file = BufWriter::new(OpenOptions::new().append(true).open(&self.idx_path)?);
        let start_data_len = data_file.get_ref().metadata()?.len();
        let start_idx_len = idx_file.get_ref().metadata()?.len();
        Ok(StorageAppender {
            storage: self,
            data_file,
            idx_file,
            buffer: Vec::new(),
            start_data_len,
            start_idx_len,
            current_data_offset: start_data_len,
            current_idx_offset: start_idx_len,
            committed: false,
            compression_level,
        })
    }

    /// Rewrites the whole `games.dat` / `games.idx` pair through fsynced temp
    /// files renamed over the originals, deciding each stored game via
    /// `plan`. This is the shared skeleton of [`Storage::rewrite_game`] and
    /// [`Storage::purge_games`]: variable-length records cannot be updated
    /// in place, so any mainline change or removal rewrites both files.
    ///
    /// The rewrite streams: one record is in memory at a time, and kept
    /// records are copied as stored bytes — never decompressed or
    /// re-encoded, so each keeps the compression level it was imported
    /// with. Only `Replace` encodes a record, at `compression_level`. Every
    /// copied record's CRC is checked on the way through, so corruption
    /// still fails the rewrite instead of being propagated.
    ///
    /// The games are exactly the records `games.idx` points at; records
    /// must be contiguous in id order (the layout every writer produces).
    ///
    /// Returns the old id -> new id map for every game `plan` kept or
    /// replaced.
    fn rewrite_pair<'a>(
        &mut self,
        mut plan: impl FnMut(CbdbGameId) -> RewriteAction<'a>,
        compression_level: i32,
    ) -> Result<HashMap<CbdbGameId, CbdbGameId>> {
        let data_tmp = self.data_path.with_extension("dat.tmp");
        let idx_tmp = self.idx_path.with_extension("idx.tmp");
        let count = self.game_count()?;

        let mut remap = HashMap::new();
        // The fresh `games.dat` streams through a block hasher so the
        // sealed checkpoint (`games.ckp`) can be installed after the
        // renames without re-reading the file.
        let (data_len, block_checksums) = {
            let mut idx_in = BufReader::new(File::open(&self.idx_path)?);
            idx_in.seek(SeekFrom::Start(format::HEADER_SIZE as u64))?;
            let mut data_in = BufReader::new(File::open(&self.data_path)?);
            data_in.seek(SeekFrom::Start(format::HEADER_SIZE as u64))?;

            let mut data_file = crate::games_checkpoint::BlockHasher::new(BufWriter::new(
                File::create(&data_tmp)?,
            ));
            Self::write_data_header(&mut data_file)?;
            let mut idx_file = BufWriter::new(File::create(&idx_tmp)?);
            Self::write_idx_header(&mut idx_file)?;

            let mut stored = Vec::new();
            let mut encoded = Vec::new();
            let mut in_offset = format::HEADER_SIZE as u64;
            let mut out_offset = format::HEADER_SIZE as u64;
            let mut next_id: u32 = 0;
            for slot in 0..count {
                let mut entry = [0u8; IDX_ENTRY_SIZE as usize];
                idx_in.read_exact(&mut entry)?;
                let (offset, stored_hash) = decode_idx_entry(&entry, slot as usize)?;
                if offset != in_offset {
                    return Err(ChessBrowserError::DatabaseCorrupt(format!(
                        "games.idx entry {slot} points at offset {offset}, but the \
                         record stream is at {in_offset}"
                    )));
                }
                read_stored_record(&mut data_in, &mut stored, &format!("game record {slot}"))?;
                in_offset += stored.len() as u64;

                let old_id = CbdbGameId(slot);
                let (record, game_hash): (&[u8], u64) = match plan(old_id) {
                    RewriteAction::Drop => continue,
                    RewriteAction::KeepRenumbered => {
                        let fresh = CbdbGameId(next_id);
                        next_id += 1;
                        remap.insert(old_id, fresh);
                        set_record_id(&mut stored, fresh);
                        (&stored, stored_hash)
                    }
                    RewriteAction::Replace {
                        id,
                        initial_fen,
                        moves,
                        game_hash,
                    } => {
                        // The replacement occupies its id, so renumbering
                        // resumes after it. (Earlier builds did not advance
                        // here, so every record behind an edited game had its
                        // embedded id shifted down by one. Readers address
                        // games by idx slot, so nothing returned wrong games.)
                        next_id = id.0 + 1;
                        remap.insert(old_id, id);
                        encode_record(&mut encoded, id, initial_fen, moves, compression_level);
                        (&encoded, game_hash)
                    }
                };

                data_file.write_all(record)?;
                idx_file.write_all(&encode_idx_entry(out_offset, game_hash))?;
                out_offset += record.len() as u64;
            }
            data_file.flush()?;
            data_file.get_ref().get_ref().sync_data()?;
            idx_file.flush()?;
            idx_file.get_ref().sync_data()?;
            data_file.finish()?
        };

        std::fs::rename(&data_tmp, &self.data_path)?;
        std::fs::rename(&idx_tmp, &self.idx_path)?;

        // Claims for the freshly rewritten pair; best-effort — a failed
        // update removes the checkpoint instead of leaving stale claims.
        if let Some(db_dir) = self.data_path.parent() {
            let idx_len = std::fs::metadata(&self.idx_path)?.len();
            crate::games_checkpoint::store_claims(
                db_dir,
                data_len,
                idx_len,
                block_checksums,
            );
        }

        Ok(remap)
    }

    /// Persists an edited game (new mainline and/or identity hash) by
    /// rewriting the whole pair; the game's id is preserved.
    ///
    /// Game records are variable-length, so the edited record cannot
    /// generally be rewritten in place: the whole data file and index file
    /// are rewritten through temp files (fsynced before the renames) and
    /// renamed over the originals. Every other record is copied as stored;
    /// the edited one is encoded at `compression_level` (the database's
    /// import default).
    pub fn rewrite_game(
        &mut self,
        id: CbdbGameId,
        initial_fen: &str,
        moves: &[String],
        game_hash: u64,
        compression_level: i32,
    ) -> Result<()> {
        if id.0 >= self.game_count()? {
            return Err(crate::ChessBrowserError::Other(format!(
                "Game {} not found",
                id.0
            )));
        }

        self.rewrite_pair(
            |old_id| {
                if old_id == id {
                    RewriteAction::Replace {
                        id,
                        initial_fen,
                        moves,
                        game_hash,
                    }
                } else {
                    // Ids are already contiguous, so renumbering is a no-op
                    // that preserves every other game's id (and bytes).
                    RewriteAction::KeepRenumbered
                }
            },
            compression_level,
        )?;

        Ok(())
    }

    /// Patches a single `games.idx` entry's hash in place. Used when metadata
    /// that is part of the game identity (White, Black or Year) changes while
    /// the mainline stays the same: the record itself is untouched, only the
    /// fixed-size hash slot and the dedup set are updated.
    pub fn update_game_hash(&mut self, id: CbdbGameId, old_hash: u64, new_hash: u64) -> Result<()> {
        let count = self.game_count()?;
        if id.0 >= count {
            return Err(crate::ChessBrowserError::Other(format!(
                "Game {} not found",
                id.0
            )));
        }

        let slot = id.0 as u64 * IDX_ENTRY_SIZE + format::HEADER_SIZE as u64;
        let mut idx_file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(&self.idx_path)?;
        idx_file.seek(SeekFrom::Start(slot))?;

        let mut entry = [0u8; IDX_ENTRY_SIZE as usize];
        idx_file.read_exact(&mut entry)?;
        let (data_offset, current_hash) = decode_idx_entry(&entry, id.0 as usize)?;
        if current_hash != old_hash {
            return Err(crate::ChessBrowserError::DatabaseCorrupt(format!(
                "games.idx entry {} holds hash {current_hash:#x}, expected {old_hash:#x}",
                id.0
            )));
        }

        let entry = encode_idx_entry(data_offset, new_hash);
        idx_file.seek(SeekFrom::Start(slot))?;
        idx_file.write_all(&entry)?;
        idx_file.flush()?;
        idx_file.sync_data()?;
        Ok(())
    }

    /// Physically removes games from the database and renumbers the survivors
    /// so ids stay contiguous (`0..N`).
    ///
    /// Because game records are variable-length, the whole `games.dat` /
    /// `games.idx` pair is rewritten through fsynced temp files renamed over
    /// the originals (see [`Storage::rewrite_pair`]). Surviving games keep
    /// their records but get new ids; the dedup hash set is reloaded from the
    /// rewritten index, so the purged games' hashes are freed for re-import.
    ///
    /// Returns the old id -> new id map for every surviving game.
    pub fn purge_games(
        &mut self,
        deleted: &HashSet<CbdbGameId>,
    ) -> Result<HashMap<CbdbGameId, CbdbGameId>> {
        // Nothing is re-encoded (survivors are copied as stored), so the
        // level is never used.
        self.rewrite_pair(
            |id| {
                if deleted.contains(&id) {
                    RewriteAction::Drop
                } else {
                    RewriteAction::KeepRenumbered
                }
            },
            DEFAULT_ZSTD_LEVEL,
        )
    }

    /// Reads one game. Opens both files for this single read; loops that
    /// read many games should hold a [`GameReader`] instead.
    pub fn read_game(&self, id: CbdbGameId) -> Result<Option<StoredGame>> {
        self.reader()?.read_game(id)
    }

    /// Opens both files once for a run of random-access reads (book scans,
    /// position-search and mask-candidate verification). The reader sees
    /// the games that existed when it was opened.
    pub(crate) fn reader(&self) -> Result<GameReader> {
        let idx = File::open(&self.idx_path)?;
        let count = Self::idx_entry_count(idx.metadata()?.len()) as u32;
        Ok(GameReader {
            idx,
            dat: File::open(&self.data_path)?,
            count,
        })
    }

    /// Opens a sequential scan over every stored game, reading one game at a
    /// time so memory stays bounded regardless of database size.
    pub fn iter_all_games(&self) -> Result<StoredGamesIter> {
        Self::open_stored_games_iter(&self.data_path, &self.idx_path)
    }

    /// Opens a sequential iterator over `[start, end)`. Both files are
    /// positioned once at the range boundary, keeping parallel consumers
    /// buffered instead of seeking for every game.
    pub fn iter_game_range(
        &self,
        start: CbdbGameId,
        end: CbdbGameId,
    ) -> Result<StoredGameRangeIter> {
        let count = self.game_count()?;
        let start = start.0.min(count);
        let end = end.0.min(count).max(start);

        let mut idx_file = File::open(&self.idx_path)?;
        let idx_offset = start as u64 * IDX_ENTRY_SIZE + format::HEADER_SIZE as u64;
        idx_file.seek(SeekFrom::Start(idx_offset))?;

        let data_offset = if start < end {
            let mut entry = [0u8; IDX_ENTRY_SIZE as usize];
            idx_file.read_exact(&mut entry)?;
            decode_idx_entry(&entry, start as usize)?.0
        } else {
            format::HEADER_SIZE as u64
        };
        idx_file.seek(SeekFrom::Start(idx_offset))?;

        let mut data_file = File::open(&self.data_path)?;
        data_file.seek(SeekFrom::Start(data_offset))?;
        Ok(StoredGameRangeIter {
            inner: StoredGamesIter {
                data: BufReader::new(data_file),
                idx: BufReader::new(idx_file),
                next_id: start,
            },
            remaining: end - start,
        })
    }

    /// Every game in memory at once. Test-only: production paths stream
    /// (see [`Self::iter_all_games`]) because this materializes the whole
    /// database.
    #[cfg(test)]
    pub fn read_all_games(&self) -> Result<Vec<StoredGame>> {
        let mut games = Vec::new();
        for game in Self::open_stored_games_iter(&self.data_path, &self.idx_path)? {
            games.push(game?);
        }
        Ok(games)
    }

    fn open_stored_games_iter(data_path: &Path, idx_path: &Path) -> Result<StoredGamesIter> {
        let mut data_file = File::open(data_path)?;
        let mut idx_file = File::open(idx_path)?;

        data_file.seek(SeekFrom::Start(format::HEADER_SIZE as u64))?;
        idx_file.seek(SeekFrom::Start(format::HEADER_SIZE as u64))?;

        Ok(StoredGamesIter {
            data: BufReader::new(data_file),
            idx: BufReader::new(idx_file),
            next_id: 0,
        })
    }
}

/// Random-access reader over the games pair that keeps both files open
/// across reads (see [`Storage::reader`]). Each read is two seeks and two or
/// three reads; [`Storage::read_game`] additionally opens and closes both
/// files every time.
pub(crate) struct GameReader {
    idx: File,
    dat: File,
    count: u32,
}

impl GameReader {
    /// Reads game `id`, or `None` when the id is past the end.
    pub(crate) fn read_game(&mut self, id: CbdbGameId) -> Result<Option<StoredGame>> {
        if id.0 >= self.count {
            return Ok(None);
        }

        let slot = id.0 as u64 * IDX_ENTRY_SIZE + format::HEADER_SIZE as u64;
        self.idx.seek(SeekFrom::Start(slot))?;
        let mut entry = [0u8; IDX_ENTRY_SIZE as usize];
        self.idx.read_exact(&mut entry)?;
        let (offset, game_hash) = decode_idx_entry(&entry, id.0 as usize)?;

        self.dat.seek(SeekFrom::Start(offset))?;
        // Most records (framing + payload) fit one small buffered read.
        let mut data = BufReader::with_capacity(1024, &mut self.dat);
        let (_, initial_fen, moves) =
            decode_record(&mut data, &format!("game record at offset {offset}"))?.ok_or_else(
                || {
                    crate::ChessBrowserError::DatabaseCorrupt(format!(
                        "games.dat has no record at offset {offset}"
                    ))
                },
            )?;
        Ok(Some(StoredGame {
            id,
            game_hash,
            initial_fen,
            moves,
        }))
    }
}

/// Reads one record's stored bytes (framing + stored payload) into `buf`
/// without decompressing, validating its flags, lengths and CRC.
fn read_stored_record<R: Read>(data: &mut R, buf: &mut Vec<u8>, context: &str) -> Result<()> {
    buf.clear();
    buf.resize(record::FIXED_PREFIX, 0);
    data.read_exact(buf)?;
    let flag = buf[4];
    let payload_len = u32::from_le_bytes(buf[9..13].try_into().unwrap()) as usize;
    let stored_len = u32::from_le_bytes(buf[13..17].try_into().unwrap()) as usize;
    let expected_crc = u64::from_le_bytes(buf[17..25].try_into().unwrap());
    if flag & !record::FLAG_ZSTD != 0 {
        return Err(ChessBrowserError::DatabaseCorrupt(format!(
            "{context}: unknown record flags {flag:#04x}"
        )));
    }
    if flag & record::FLAG_ZSTD == 0 && stored_len != payload_len {
        return Err(ChessBrowserError::DatabaseCorrupt(format!(
            "{context}: uncompressed record has mismatched lengths"
        )));
    }
    buf.resize(record::FIXED_PREFIX + stored_len, 0);
    data.read_exact(&mut buf[record::FIXED_PREFIX..])?;
    if record_crc(buf) != expected_crc {
        return Err(ChessBrowserError::DatabaseCorrupt(format!(
            "{context}: record checksum mismatch (data is corrupted)"
        )));
    }
    Ok(())
}

/// The CRC a record's framing should carry: xxh3-64 over the fixed fields
/// before the CRC slot plus the stored payload (see `encode_record`).
fn record_crc(record: &[u8]) -> u64 {
    let mut crc = Xxh3::new();
    crc.update(&record[..record::FIXED_PREFIX - 8]);
    crc.update(&record[record::FIXED_PREFIX..]);
    crc.digest()
}

/// Rewrites a stored record's game id in place, re-sealing its CRC. A
/// no-op (bytes untouched) when the id is unchanged.
fn set_record_id(record: &mut [u8], id: CbdbGameId) {
    if record[0..4] == id.0.to_le_bytes() {
        return;
    }
    record[0..4].copy_from_slice(&id.0.to_le_bytes());
    let crc = record_crc(record);
    record[record::FIXED_PREFIX - 8..record::FIXED_PREFIX].copy_from_slice(&crc.to_le_bytes());
}

/// Sequential reader over every game in a database, yielding one
/// [`StoredGame`] at a time. Memory is proportional to a single game, never
/// to the total number of games.
pub struct StoredGamesIter {
    data: BufReader<File>,
    idx: BufReader<File>,
    next_id: u32,
}

/// Bounded sequential view over a contiguous game-id range.
pub struct StoredGameRangeIter {
    inner: StoredGamesIter,
    remaining: u32,
}

impl Iterator for StoredGameRangeIter {
    type Item = Result<StoredGame>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.remaining == 0 {
            return None;
        }
        self.remaining -= 1;
        self.inner.next()
    }
}

impl Iterator for StoredGamesIter {
    type Item = Result<StoredGame>;

    fn next(&mut self) -> Option<Self::Item> {
        let id = self.next_id;
        let (initial_fen, moves) = match decode_record(
            &mut self.data,
            &format!("game record {id} in sequential scan"),
        ) {
            Ok(Some((_, fen, moves))) => (fen, moves),
            Ok(None) => return None,
            Err(e) => return Some(Err(e)),
        };

        let mut entry = [0u8; IDX_ENTRY_SIZE as usize];
        if let Err(e) = self.idx.read_exact(&mut entry) {
            return Some(Err(e.into()));
        }
        let game_hash = match decode_idx_entry(&entry, id as usize) {
            Ok((_, hash)) => hash,
            Err(e) => return Some(Err(e)),
        };

        self.next_id += 1;
        Some(Ok(StoredGame {
            id: CbdbGameId(id),
            game_hash,
            initial_fen,
            moves,
        }))
    }
}

/// Appends games during an ingest with file handles kept open and each
/// game record written as a single buffered write.
///
/// If the appender is dropped without calling [`StorageAppender::finish`],
/// the partially written data and index entries are truncated back to the
/// lengths captured at [`Storage::begin_append`].
/// [`StorageAppender::finish`] syncs both files so a subsequent SQLite
/// commit can never reference unflushed bytes.
pub struct StorageAppender<'a> {
    storage: &'a mut Storage,
    data_file: BufWriter<File>,
    idx_file: BufWriter<File>,
    buffer: Vec<u8>,
    start_data_len: u64,
    start_idx_len: u64,
    current_data_offset: u64,
    current_idx_offset: u64,
    committed: bool,
    /// zstd level for this run's records (`DEFAULT_ZSTD_LEVEL` unless the
    /// caller opted into `begin_append_with_compression`).
    compression_level: i32,
}

impl StorageAppender<'_> {
    /// Marks the append as successful so the drop guard keeps the data.
    pub fn finish(&mut self) -> Result<()> {
        self.data_file.flush()?;
        self.data_file.get_ref().sync_data()?;
        self.idx_file.flush()?;
        self.idx_file.get_ref().sync_data()?;
        // Extend the sealed checkpoint over the appended tail. Best-effort:
        // the checkpoint is a performance/integrity sidecar, never a
        // correctness dependency, and a failed update removes it rather
        // than leaving claims that outrun the files.
        if let Some(db_dir) = self.storage.data_path.parent() {
            crate::games_checkpoint::extend_after_append(db_dir);
        }
        self.committed = true;
        Ok(())
    }

    pub fn write_game(
        &mut self,
        id: CbdbGameId,
        initial_fen: &str,
        moves: &[GameMove],
        game_hash: u64,
    ) -> Result<()> {
        let buffer = &mut self.buffer;
        buffer.clear();
        let ucis: Vec<String> = moves.iter().map(|m| m.uci.clone()).collect();
        encode_record(buffer, id, initial_fen, &ucis, self.compression_level);

        let offset = self.current_data_offset;
        self.data_file.write_all(buffer)?;
        self.current_data_offset += buffer.len() as u64;

        let entry = encode_idx_entry(offset, game_hash);
        self.idx_file.write_all(&entry)?;
        self.current_idx_offset += IDX_ENTRY_SIZE;

        Ok(())
    }
}

impl Drop for StorageAppender<'_> {
    fn drop(&mut self) {
        if !self.committed {
            let _ = self.data_file.flush();
            let _ = self.idx_file.flush();
            // The appender's own handles are append-only, which cannot
            // truncate on Windows; reopen with write access instead.
            let _ = truncate_to_len(&self.storage.data_path, self.start_data_len);
            let _ = truncate_to_len(&self.storage.idx_path, self.start_idx_len);
        }
    }
}

/// Truncates `path` back to `len` through a fresh write-only handle.
fn truncate_to_len(path: &Path, len: u64) -> std::io::Result<()> {
    let file = OpenOptions::new().write(true).open(path)?;
    file.set_len(len)
}

/// Recursively sums the size of every file under `path` (`du`-style).
///
/// I/O failures are tolerated and counted as zero: callers use this for
/// reporting (property panels, compaction reports, disk-headroom checks),
/// where a transient unreadable entry must not fail the whole operation.
pub(crate) fn dir_size(path: &Path) -> u64 {
    let mut total = 0;
    let Ok(entries) = std::fs::read_dir(path) else {
        return 0;
    };
    for entry in entries.flatten() {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        let entry_path = entry.path();
        if file_type.is_dir() {
            total += dir_size(&entry_path);
        } else if file_type.is_file() {
            total += entry.metadata().map(|m| m.len()).unwrap_or(0);
        }
    }
    total
}

/// Writes `bytes` to a sibling temp file and atomically renames it over
/// `path`, so readers never observe a partially written file. The temp name
/// embeds the pid so concurrent writers cannot clobber each other's temps.
pub(crate) fn atomic_write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_file_name(format!(
        ".{}.tmp{}",
        path.file_name().and_then(|n| n.to_str()).unwrap_or("file"),
        std::process::id()
    ));
    std::fs::write(&tmp, bytes)?;
    if let Err(e) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    static TEST_COUNTER: AtomicU32 = AtomicU32::new(0);

    fn temp_path() -> PathBuf {
        let dir = std::env::temp_dir().join("chess_browser_storage_test");
        std::fs::create_dir_all(&dir).unwrap();
        let n = TEST_COUNTER.fetch_add(1, Ordering::SeqCst);
        let path = dir.join(format!("s_{n}"));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    const STD_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

    #[test]
    fn test_abandoned_append_rolls_back_files() {
        let path = temp_path();
        let mut storage = Storage::open(&path).unwrap();

        {
            let mut appender = storage.begin_append().unwrap();
            appender
                .write_game(CbdbGameId(0), STD_FEN, &[], 0x1234)
                .unwrap();
            appender
                .write_game(CbdbGameId(1), STD_FEN, &[], 0x5678)
                .unwrap();
        }

        assert_eq!(storage.game_count().unwrap(), 0);
        assert!(!storage.has_game(0x1234).unwrap());
        assert!(!storage.has_game(0x5678).unwrap());

        let _ = std::fs::remove_dir_all(&path);
    }

    #[test]
    fn test_finished_append_keeps_games() {
        let path = temp_path();
        let mut storage = Storage::open(&path).unwrap();

        {
            let mut appender = storage.begin_append().unwrap();
            appender
                .write_game(CbdbGameId(0), STD_FEN, &[], 0x1234)
                .unwrap();
            appender.finish().unwrap();
        }

        assert_eq!(storage.game_count().unwrap(), 1);
        assert!(storage.has_game(0x1234).unwrap());

        let _ = std::fs::remove_dir_all(&path);
    }

    #[test]
    fn test_read_hash_ids_uses_index_records() {
        let path = temp_path();
        let mut storage = Storage::open(&path).unwrap();
        appender_write(
            &mut storage,
            &[
                (CbdbGameId(0), 0x1234),
                (CbdbGameId(1), 0x5678),
                (CbdbGameId(2), 0x1234),
            ],
        );

        assert_eq!(
            storage.read_hash_ids().unwrap(),
            HashMap::from([
                (0x1234, vec![CbdbGameId(0), CbdbGameId(2)]),
                (0x5678, vec![CbdbGameId(1)]),
            ])
        );

        let _ = std::fs::remove_dir_all(&path);
    }

    #[test]
    fn range_iterator_reads_only_its_contiguous_ids() {
        let path = temp_path();
        let mut storage = Storage::open(&path).unwrap();
        appender_write(
            &mut storage,
            &[
                (CbdbGameId(0), 0x1111),
                (CbdbGameId(1), 0x2222),
                (CbdbGameId(2), 0x3333),
            ],
        );

        let ids: Vec<_> = storage
            .iter_game_range(CbdbGameId(1), CbdbGameId(3))
            .unwrap()
            .map(|game| game.unwrap().id)
            .collect();
        assert_eq!(ids, vec![CbdbGameId(1), CbdbGameId(2)]);

        let _ = std::fs::remove_dir_all(&path);
    }

    fn appender_write(storage: &mut Storage, games: &[(CbdbGameId, u64)]) {
        let mut appender = storage.begin_append().unwrap();
        for (id, hash) in games {
            appender.write_game(*id, STD_FEN, &[], *hash).unwrap();
        }
        appender.finish().unwrap();
    }

    /// A long game forces the zstd path; round-tripping must reproduce the
    /// exact move list.
    #[test]
    fn compressed_records_roundtrip() {
        let path = temp_path();
        let mut storage = Storage::open(&path).unwrap();

        // Shared opening prefix repeated many times compresses well.
        let moves: Vec<String> = (0..400)
            .map(|i| {
                if i % 2 == 0 {
                    "e2e4".to_string()
                } else {
                    "e7e5".to_string()
                }
            })
            .collect();
        {
            let mut appender = storage.begin_append().unwrap();
            appender
                .write_game(
                    CbdbGameId(0),
                    STD_FEN,
                    &[GameMove {
                        uci: moves[0].clone(),
                    }],
                    0xAA,
                )
                .unwrap();
            appender.finish().unwrap();
        }

        let game = storage.read_game(CbdbGameId(0)).unwrap().unwrap();
        assert_eq!(game.moves.len(), 1);

        // Rewrite with the full long mainline through rewrite_game so both
        // encode paths are exercised, then verify byte-level compression.
        storage
            .rewrite_game(CbdbGameId(0), STD_FEN, &moves, 0xBB, DEFAULT_ZSTD_LEVEL)
            .unwrap();
        let game = storage.read_game(CbdbGameId(0)).unwrap().unwrap();
        assert_eq!(game.game_hash, 0xBB);
        assert_eq!(game.moves, moves);

        let data_len = std::fs::metadata(path.join("games.dat")).unwrap().len();
        // 400 moves x ~5 raw bytes + fen would be >2KB uncompressed.
        assert!(
            data_len < 1600,
            "expected compression to shrink the record, got {data_len} bytes"
        );

        let all = storage.read_all_games().unwrap();
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].moves.len(), 400);
        assert_eq!(all[0].initial_fen, STD_FEN);

        let _ = std::fs::remove_dir_all(&path);
    }

    /// Non-default compression levels are an encode-time choice only:
    /// records written at another level must round-trip exactly like
    /// default-level ones.
    #[test]
    fn custom_compression_level_roundtrips() {
        let path = temp_path();
        let mut storage = Storage::open(&path).unwrap();

        let moves: Vec<String> = (0..300)
            .map(|i| {
                if i % 2 == 0 {
                    "e2e4".to_string()
                } else {
                    "e7e5".to_string()
                }
            })
            .collect();
        {
            let mut appender = storage.begin_append_with_compression(19).unwrap();
            let game_moves: Vec<GameMove> =
                moves.iter().map(|uci| GameMove { uci: uci.clone() }).collect();
            appender
                .write_game(CbdbGameId(0), STD_FEN, &game_moves, 0xCC)
                .unwrap();
            appender.finish().unwrap();
        }

        let game = storage.read_game(CbdbGameId(0)).unwrap().unwrap();
        assert_eq!(game.moves, moves);

        // Decompression is level-independent, so every reader path sees the
        // exact original payload.
        let all = storage.read_all_games().unwrap();
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].game_hash, 0xCC);
        assert_eq!(all[0].moves, moves);

        let _ = std::fs::remove_dir_all(&path);
    }

    /// Flipping a payload byte must surface as a typed corruption error,
    /// not silent garbage.
    #[test]
    fn corrupted_record_is_detected_on_read() {
        let path = temp_path();
        let mut storage = Storage::open(&path).unwrap();
        let long_fen = format!("{STD_FEN}{}", "x".repeat(300));
        appender_write(&mut storage, &[(CbdbGameId(0), 0x1111)]);
        storage
            .rewrite_game(CbdbGameId(0), &long_fen, &[], 0x2222, DEFAULT_ZSTD_LEVEL)
            .unwrap();

        let data_path = path.join("games.dat");
        let mut bytes = std::fs::read(&data_path).unwrap();
        let mid = bytes.len() / 2;
        bytes[mid] ^= 0xFF;
        std::fs::write(&data_path, &bytes).unwrap();

        // Drop cached hashes so read_game re-reads from disk.
        let storage = Storage::open_existing(&path).unwrap();
        let err = storage.read_game(CbdbGameId(0)).unwrap_err();
        assert!(
            matches!(err, crate::ChessBrowserError::DatabaseCorrupt(_)),
            "unexpected error: {err}"
        );

        let _ = std::fs::remove_dir_all(&path);
    }

    /// Flipping a byte inside a games.idx entry must be caught by the entry
    /// checksum.
    #[test]
    fn corrupted_idx_entry_is_detected() {
        let path = temp_path();
        let mut storage = Storage::open(&path).unwrap();
        appender_write(&mut storage, &[(CbdbGameId(0), 0x1111)]);

        let idx_path = path.join("games.idx");
        let mut bytes = std::fs::read(&idx_path).unwrap();
        bytes[format::HEADER_SIZE + 3] ^= 0x01;
        std::fs::write(&idx_path, &bytes).unwrap();

        let storage = Storage::open_existing(&path).unwrap();
        let err = storage.read_game(CbdbGameId(0)).unwrap_err();
        assert!(
            matches!(err, crate::ChessBrowserError::DatabaseCorrupt(_)),
            "unexpected error: {err}"
        );
        assert!(err.to_string().contains("games.idx"));

        let _ = std::fs::remove_dir_all(&path);
    }

    #[test]
    fn legacy_games_dat_is_rejected_with_version_error() {
        let path = temp_path();
        // Hand-build a legacy v3 games.dat (8-byte flat header).
        let mut legacy = Vec::new();
        legacy.extend_from_slice(&format::MAGIC);
        legacy.extend_from_slice(&3u16.to_le_bytes());
        legacy.extend_from_slice(&0u16.to_le_bytes());
        std::fs::write(path.join("games.dat"), &legacy).unwrap();
        std::fs::write(path.join("games.idx"), &legacy).unwrap();

        let err = match Storage::open_existing(&path) {
            Err(e) => e,
            Ok(_) => panic!("expected legacy open to fail"),
        };
        assert!(
            matches!(
                err,
                crate::ChessBrowserError::IncompatibleVersion { found: 3, .. }
            ),
            "unexpected error: {err}"
        );

        let _ = std::fs::remove_dir_all(&path);
    }

    #[test]
    fn test_purge_games_compacts_and_renumbers() {
        let path = temp_path();
        let mut storage = Storage::open(&path).unwrap();
        appender_write(
            &mut storage,
            &[
                (CbdbGameId(0), 0x1111),
                (CbdbGameId(1), 0x2222),
                (CbdbGameId(2), 0x3333),
            ],
        );

        let remap = storage
            .purge_games(&HashSet::from([CbdbGameId(1)]))
            .unwrap();
        assert_eq!(
            remap,
            HashMap::from([
                (CbdbGameId(0), CbdbGameId(0)),
                (CbdbGameId(2), CbdbGameId(1))
            ])
        );
        assert_eq!(storage.game_count().unwrap(), 2);
        assert!(storage.has_game(0x1111).unwrap());
        assert!(!storage.has_game(0x2222).unwrap());
        assert!(storage.has_game(0x3333).unwrap());

        let survivor = storage.read_game(CbdbGameId(1)).unwrap().unwrap();
        assert_eq!(survivor.id, CbdbGameId(1));
        assert_eq!(survivor.game_hash, 0x3333);

        // A fresh append continues the compacted sequence.
        appender_write(&mut storage, &[(CbdbGameId(2), 0x4444)]);
        assert_eq!(storage.game_count().unwrap(), 3);
        assert_eq!(
            storage.read_game(CbdbGameId(2)).unwrap().unwrap().game_hash,
            0x4444
        );

        // Purge nothing leaves the files untouched.
        let remap = storage.purge_games(&HashSet::new()).unwrap();
        assert_eq!(
            remap,
            HashMap::from([
                (CbdbGameId(0), CbdbGameId(0)),
                (CbdbGameId(1), CbdbGameId(1)),
                (CbdbGameId(2), CbdbGameId(2))
            ])
        );
        assert_eq!(storage.game_count().unwrap(), 3);

        let _ = std::fs::remove_dir_all(&path);
    }

    /// Byte range of each record in `games.dat`, in id order.
    fn record_bytes(path: &Path) -> Vec<Vec<u8>> {
        let data = std::fs::read(path.join("games.dat")).unwrap();
        let idx = std::fs::read(path.join("games.idx")).unwrap();
        let offsets: Vec<usize> = idx[format::HEADER_SIZE..]
            .as_chunks::<{ IDX_ENTRY_SIZE as usize }>()
            .0
            .iter()
            .enumerate()
            .map(|(slot, entry)| decode_idx_entry(entry, slot).unwrap().0 as usize)
            .collect();
        offsets
            .iter()
            .enumerate()
            .map(|(i, &start)| data[start..offsets.get(i + 1).copied().unwrap_or(data.len())].to_vec())
            .collect()
    }

    fn long_moves(n: usize) -> Vec<String> {
        (0..n)
            .map(|i| if i % 2 == 0 { "g1f3" } else { "g8f6" }.to_string())
            .collect()
    }

    /// Rewrites copy untouched records as stored (no decompress/re-encode,
    /// so their import-time level survives) and encode only the replaced
    /// record, at the level they are given.
    #[test]
    fn rewrite_copies_untouched_records_verbatim() {
        let path = temp_path();
        let mut storage = Storage::open(&path).unwrap();
        let moves = long_moves(300);
        {
            let mut appender = storage.begin_append_with_compression(19).unwrap();
            let game_moves: Vec<GameMove> =
                moves.iter().map(|uci| GameMove { uci: uci.clone() }).collect();
            for (id, hash) in [(0, 0xA0), (1, 0xA1), (2, 0xA2)] {
                appender
                    .write_game(CbdbGameId(id), STD_FEN, &game_moves, hash)
                    .unwrap();
            }
            appender.finish().unwrap();
        }
        let before = record_bytes(&path);

        let edited = long_moves(200);
        storage
            .rewrite_game(CbdbGameId(1), STD_FEN, &edited, 0xB1, 1)
            .unwrap();
        let after = record_bytes(&path);
        assert_eq!(after[0], before[0]);
        assert_eq!(after[2], before[2]);
        let mut expected = Vec::new();
        encode_record(&mut expected, CbdbGameId(1), STD_FEN, &edited, 1);
        assert_eq!(after[1], expected, "edited record is encoded at the given level");

        // Purge: survivors keep their payload bytes; a renumbered one only
        // has its id (and CRC) patched, and still reads back intact.
        let remap = storage
            .purge_games(&HashSet::from([CbdbGameId(0)]))
            .unwrap();
        assert_eq!(remap[&CbdbGameId(2)], CbdbGameId(1));
        let purged = record_bytes(&path);
        assert_eq!(purged.len(), 2);
        assert_eq!(purged[1][4..17], before[2][4..17]);
        assert_eq!(purged[1][record::FIXED_PREFIX..], before[2][record::FIXED_PREFIX..]);
        assert_eq!(purged[1][0..4], 1u32.to_le_bytes());

        let mut reader = storage.reader().unwrap();
        let game = reader.read_game(CbdbGameId(1)).unwrap().unwrap();
        assert_eq!(game.moves, moves);
        assert_eq!(game.game_hash, 0xA2);
        let game = reader.read_game(CbdbGameId(0)).unwrap().unwrap();
        assert_eq!(game.moves, edited);
        assert!(reader.read_game(CbdbGameId(2)).unwrap().is_none());

        let _ = std::fs::remove_dir_all(&path);
    }

    /// A corrupted record fails the rewrite instead of being copied on.
    #[test]
    fn rewrite_refuses_to_copy_a_corrupt_record() {
        let path = temp_path();
        let mut storage = Storage::open(&path).unwrap();
        appender_write(
            &mut storage,
            &[(CbdbGameId(0), 0x1), (CbdbGameId(1), 0x2)],
        );
        let data_path = path.join("games.dat");
        let mut bytes = std::fs::read(&data_path).unwrap();
        let last = bytes.len() - 1;
        bytes[last] ^= 0xFF;
        std::fs::write(&data_path, &bytes).unwrap();

        let err = storage
            .rewrite_game(CbdbGameId(0), STD_FEN, &[], 0x3, DEFAULT_ZSTD_LEVEL)
            .unwrap_err();
        assert!(
            matches!(err, crate::ChessBrowserError::DatabaseCorrupt(_)),
            "unexpected error: {err}"
        );
        assert_eq!(std::fs::read(&data_path).unwrap(), bytes, "original left in place");

        let _ = std::fs::remove_dir_all(&path);
    }

    #[test]
    fn test_purge_all_games_leaves_empty_database() {
        let path = temp_path();
        let mut storage = Storage::open(&path).unwrap();
        appender_write(
            &mut storage,
            &[(CbdbGameId(0), 0x1111), (CbdbGameId(1), 0x2222)],
        );

        let remap = storage
            .purge_games(&HashSet::from([CbdbGameId(0), CbdbGameId(1)]))
            .unwrap();
        assert!(remap.is_empty());
        assert_eq!(storage.game_count().unwrap(), 0);
        assert!(!storage.has_game(0x1111).unwrap());

        // Can still ingest into the emptied database.
        appender_write(&mut storage, &[(CbdbGameId(0), 0x5555)]);
        assert_eq!(storage.game_count().unwrap(), 1);

        let _ = std::fs::remove_dir_all(&path);
    }
}
