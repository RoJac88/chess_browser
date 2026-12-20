use std::collections::{HashMap, HashSet};
use std::fs::{File, OpenOptions};
use std::io::{BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use xxhash_rust::xxh3::{xxh3_64, xxh3_64_with_seed};

use crate::{
    ChessBrowserError, Result,
    board::BoardState,
    format::{self, Header},
    metadata_db::STANDARD_START_FEN,
    move_code,
    pgn::GameMove,
    types::CbdbGameId,
};

/// `games.idx` entry: data offset + identity hash + CRC over both.
pub(crate) const IDX_ENTRY_SIZE: u64 = 24;
const IDX_ENTRY_FIXED: usize = 16; // offset + hash, covered by the entry CRC

/// Wire format of one game record (`games.dat` component version 2).
///
/// ```text
/// varint body_len | body[body_len] | crc u32
/// body = flags u8
///        [varint fen_len | fen]              when flags has FEN
///        moves                               to the end of the body
/// moves = u16 move code per ply              (little-endian)
///       | u8 len | UCI text, per ply         when flags has TEXT
/// ```
///
/// Records leave out the standard starting position; `FEN` marks a game
/// with its own. Moves are [`move_code`]s unless one of them has no code,
/// in which case the whole mainline is stored as text. The CRC is the low
/// 32 bits of xxh3-64 over the length and body, seeded with the game id, so
/// an index entry pointing at another game's record fails it just like a
/// damaged record does. Records hold no game id and no move count:
/// `games.idx` addresses them, and the body length bounds the moves.
mod record {
    pub(super) const FLAG_FEN: u8 = 1;
    pub(super) const FLAG_TEXT: u8 = 2;
    pub(super) const KNOWN_FLAGS: u8 = FLAG_FEN | FLAG_TEXT;
    pub(super) const CRC_LEN: usize = 4;
    /// Longer bodies are corrupt lengths, not games: a 65,535-ply mainline
    /// of text is under 400 KiB.
    pub(super) const MAX_BODY: u64 = 1 << 24;
    /// Bytes a random-access read fetches up front: the whole record for
    /// all but the longest games.
    pub(super) const PROBE: usize = 512;
    /// A varint is at most this long.
    pub(super) const MAX_VARINT: usize = 10;
}

fn push_varint(buf: &mut Vec<u8>, mut value: u64) {
    while value >= 0x80 {
        buf.push(value as u8 | 0x80);
        value >>= 7;
    }
    buf.push(value as u8);
}

fn varint_len(value: u64) -> u64 {
    u64::from((64 - value.max(1).leading_zeros()).div_ceil(7))
}

/// The varint at the start of `bytes` and its length; `None` when it is cut
/// short or overlong.
fn parse_varint(bytes: &[u8]) -> Option<(u64, usize)> {
    let mut value = 0u64;
    for (i, &byte) in bytes.iter().take(record::MAX_VARINT).enumerate() {
        value |= u64::from(byte & 0x7F) << (7 * i);
        if byte & 0x80 == 0 {
            return Some((value, i + 1));
        }
    }
    None
}

/// CRC of a record's length and body (everything before the CRC field).
fn record_crc(bytes: &[u8], id: CbdbGameId) -> u32 {
    xxh3_64_with_seed(bytes, u64::from(id.0)) as u32
}

fn corrupt(context: &dyn Fn() -> String, what: &str) -> ChessBrowserError {
    ChessBrowserError::DatabaseCorrupt(format!("{}: {what}", context()))
}

/// Writes the wire bytes of one game record into `buf` (replacing its
/// contents). Fails only for a move whose text is over 255 bytes, which no
/// parser produces.
fn encode_record<'a>(
    buf: &mut Vec<u8>,
    id: CbdbGameId,
    initial_fen: &str,
    moves: impl Iterator<Item = &'a str> + Clone,
) -> Result<()> {
    buf.clear();
    let custom_fen = initial_fen != STANDARD_START_FEN;
    let coded = moves
        .clone()
        .all(|uci| move_code::from_uci(uci) != move_code::UNKNOWN);

    let mut flags = 0u8;
    let mut body_len = 1u64;
    if custom_fen {
        flags |= record::FLAG_FEN;
        let len = initial_fen.len() as u64;
        body_len += varint_len(len) + len;
    }
    if !coded {
        flags |= record::FLAG_TEXT;
    }
    for uci in moves.clone() {
        if coded {
            body_len += 2;
        } else if uci.len() > usize::from(u8::MAX) {
            return Err(ChessBrowserError::Other(format!(
                "game {}: move text of {} bytes cannot be stored",
                id.0,
                uci.len()
            )));
        } else {
            body_len += 1 + uci.len() as u64;
        }
    }

    push_varint(buf, body_len);
    buf.push(flags);
    if custom_fen {
        push_varint(buf, initial_fen.len() as u64);
        buf.extend_from_slice(initial_fen.as_bytes());
    }
    for uci in moves {
        if coded {
            buf.extend_from_slice(&move_code::from_uci(uci).to_le_bytes());
        } else {
            buf.push(uci.len() as u8);
            buf.extend_from_slice(uci.as_bytes());
        }
    }
    debug_assert_eq!(buf.len() as u64, varint_len(body_len) + body_len);
    let crc = record_crc(buf, id);
    buf.extend_from_slice(&crc.to_le_bytes());
    Ok(())
}

/// Total record size implied by its leading length, validated.
fn record_size(body_len: u64, varint_len: usize, context: &dyn Fn() -> String) -> Result<usize> {
    if body_len == 0 || body_len > record::MAX_BODY {
        return Err(corrupt(context, &format!("record length {body_len} is out of range")));
    }
    Ok(varint_len + body_len as usize + record::CRC_LEN)
}

/// Reads one record's stored bytes (length, body and CRC) from a stream
/// into `buf`, without checking them. Returns `false` at a clean end of
/// stream; a record cut short is corruption.
fn read_record_bytes<R: Read>(
    data: &mut R,
    buf: &mut Vec<u8>,
    context: &dyn Fn() -> String,
) -> Result<bool> {
    buf.clear();
    let mut byte = [0u8; 1];
    loop {
        match data.read_exact(&mut byte) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                if buf.is_empty() {
                    return Ok(false);
                }
                return Err(corrupt(context, "record length is cut short"));
            }
            Err(e) => return Err(e.into()),
        }
        buf.push(byte[0]);
        if byte[0] & 0x80 == 0 {
            break;
        }
        if buf.len() == record::MAX_VARINT {
            return Err(corrupt(context, "record length is malformed"));
        }
    }
    let (body_len, len_bytes) = parse_varint(buf).expect("the loop stops at a complete varint");
    let total = record_size(body_len, len_bytes, context)?;
    buf.resize(total, 0);
    match data.read_exact(&mut buf[len_bytes..]) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
            Err(corrupt(context, "record is cut short"))
        }
        Err(e) => Err(e.into()),
    }
}

/// Reads the record at `offset` into `buf`: one read for most records.
fn read_record_at(
    file: &mut File,
    offset: u64,
    buf: &mut Vec<u8>,
    context: &dyn Fn() -> String,
) -> Result<()> {
    file.seek(SeekFrom::Start(offset))?;
    buf.clear();
    buf.resize(record::PROBE, 0);
    let mut filled = 0;
    while filled < buf.len() {
        match file.read(&mut buf[filled..]) {
            Ok(0) => break,
            Ok(n) => filled += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e.into()),
        }
    }
    let Some((body_len, len_bytes)) = parse_varint(&buf[..filled]) else {
        return Err(corrupt(context, &format!("games.dat has no record at offset {offset}")));
    };
    let total = record_size(body_len, len_bytes, context)?;
    if total <= filled {
        buf.truncate(total);
        return Ok(());
    }
    buf.resize(total, 0);
    match file.read_exact(&mut buf[filled..]) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
            Err(corrupt(context, "record is cut short"))
        }
        Err(e) => Err(e.into()),
    }
}

/// Checks a stored record's CRC against game `id`.
fn check_record(bytes: &[u8], id: CbdbGameId, context: &dyn Fn() -> String) -> Result<()> {
    let end = bytes.len() - record::CRC_LEN;
    let stored = u32::from_le_bytes(bytes[end..].try_into().unwrap());
    if record_crc(&bytes[..end], id) != stored {
        return Err(corrupt(context, "record checksum mismatch (data is corrupted)"));
    }
    Ok(())
}

/// Checks a stored record (as read by [`read_record_bytes`] or
/// [`read_record_at`]) against game `id` and decodes it.
fn decode_record(
    bytes: &[u8],
    id: CbdbGameId,
    context: &dyn Fn() -> String,
) -> Result<(Option<String>, RecordMoves)> {
    check_record(bytes, id, context)?;
    let (_, len_bytes) = parse_varint(bytes).expect("read helpers validate the length");
    let body = &bytes[len_bytes..bytes.len() - record::CRC_LEN];
    let flags = body[0];
    if flags & !record::KNOWN_FLAGS != 0 {
        return Err(corrupt(context, &format!("unknown record flags {flags:#04x}")));
    }
    let mut rest = &body[1..];

    let fen = if flags & record::FLAG_FEN != 0 {
        let Some((len, n)) = parse_varint(rest) else {
            return Err(corrupt(context, "record FEN length is malformed"));
        };
        rest = &rest[n..];
        let len = usize::try_from(len).unwrap_or(usize::MAX);
        if len > rest.len() {
            return Err(corrupt(context, "record FEN is cut short"));
        }
        let fen = String::from_utf8(rest[..len].to_vec())?;
        rest = &rest[len..];
        Some(fen)
    } else {
        None
    };

    let moves = if flags & record::FLAG_TEXT != 0 {
        let mut moves = Vec::new();
        while let Some((&len, tail)) = rest.split_first() {
            let len = usize::from(len);
            if tail.len() < len {
                return Err(corrupt(context, "truncated move bytes"));
            }
            moves.push(String::from_utf8(tail[..len].to_vec())?);
            rest = &tail[len..];
        }
        RecordMoves::Text(moves)
    } else {
        let (pairs, odd) = rest.as_chunks::<2>();
        if !odd.is_empty() {
            return Err(corrupt(context, "truncated move table"));
        }
        let codes: Vec<u16> = pairs.iter().map(|pair| u16::from_le_bytes(*pair)).collect();
        if let Some(bad) = codes.iter().find(|&&code| !move_code::is_move(code)) {
            return Err(corrupt(context, &format!("invalid move code {bad:#06x}")));
        }
        RecordMoves::Codes(codes)
    };
    Ok((fen, moves))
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

fn idx_slot(id: CbdbGameId) -> u64 {
    id.0 as u64 * IDX_ENTRY_SIZE + format::HEADER_SIZE as u64
}

/// Reads game `id`'s `games.idx` entry: `(offset, hash)`.
fn read_idx_entry(idx: &mut File, id: CbdbGameId) -> Result<(u64, u64)> {
    idx.seek(SeekFrom::Start(idx_slot(id)))?;
    let mut entry = [0u8; IDX_ENTRY_SIZE as usize];
    idx.read_exact(&mut entry)?;
    decode_idx_entry(&entry, id.0 as usize)
}

/// Overwrites game `id`'s `games.idx` entry in place and syncs it. Journal
/// recovery uses it to put back the entry an interrupted edit replaced.
pub(crate) fn write_idx_entry(
    idx_path: &Path,
    id: CbdbGameId,
    offset: u64,
    hash: u64,
) -> Result<()> {
    let mut idx = OpenOptions::new().write(true).open(idx_path)?;
    idx.seek(SeekFrom::Start(idx_slot(id)))?;
    idx.write_all(&encode_idx_entry(offset, hash))?;
    idx.sync_data()?;
    Ok(())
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

/// Encodes one record for a migration writing a fresh `games.dat`.
pub(crate) fn encode_record_for_migration(
    buf: &mut Vec<u8>,
    id: CbdbGameId,
    initial_fen: &str,
    moves: &[String],
) -> Result<()> {
    encode_record(buf, id, initial_fen, moves.iter().map(String::as_str))
}

/// Reads the next record of a `games.dat` whose records are stored in id
/// order with nothing between them (the layout migrations write), checks it
/// against `id` and returns its size; `None` at the end of the file.
pub(crate) fn next_record_size<R: Read>(
    data: &mut R,
    id: CbdbGameId,
    buf: &mut Vec<u8>,
) -> Result<Option<u64>> {
    let context = || format!("game record {}", id.0);
    if !read_record_bytes(data, buf, &context)? {
        return Ok(None);
    }
    decode_record(buf, id, &context)?;
    Ok(Some(buf.len() as u64))
}


pub struct Storage {
    data_path: PathBuf,
    idx_path: PathBuf,
}

/// A rewrite of the games pair written to synced temp files (see
/// [`Storage::prepare_rewrite`]), waiting to be installed.
pub(crate) struct PendingRewrite {
    remap: HashMap<CbdbGameId, CbdbGameId>,
    data_len: u64,
    block_checksums: Vec<u64>,
}

#[derive(Debug)]
pub struct StoredGame {
    pub game_hash: u64,
    pub initial_fen: String,
    pub moves: Vec<String>,
}

/// A game's mainline as its record stores it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RecordMoves {
    /// One [`move_code`] per ply.
    Codes(Vec<u16>),
    /// UCI text, for mainlines with a move that has no code.
    Text(Vec<String>),
}

/// A stored game in record form: what replay loops (index rebuilds, the
/// opening book, position search) read. Unlike [`StoredGame`] it allocates
/// no string per move, and a game from the standard start needs no FEN.
#[derive(Debug)]
pub(crate) struct GameRecord {
    pub id: CbdbGameId,
    pub game_hash: u64,
    /// The starting position; `None` for the standard one.
    pub fen: Option<String>,
    pub moves: RecordMoves,
}

impl GameRecord {
    pub(crate) fn initial_fen(&self) -> &str {
        self.fen.as_deref().unwrap_or(STANDARD_START_FEN)
    }

    /// A board at the game's starting position.
    pub(crate) fn start_board(&self) -> Result<BoardState> {
        BoardState::new(self.fen.as_deref())
    }

    pub(crate) fn move_count(&self) -> usize {
        match &self.moves {
            RecordMoves::Codes(codes) => codes.len(),
            RecordMoves::Text(moves) => moves.len(),
        }
    }

    /// Plays move `ply` (0-based) on `board`.
    pub(crate) fn apply(&self, board: &mut BoardState, ply: usize) -> Result<()> {
        match &self.moves {
            RecordMoves::Codes(codes) => {
                let uci = move_code::to_uci_move(codes[ply])
                    .expect("decoded records hold valid move codes");
                board.apply_uci_move(&uci)
            }
            RecordMoves::Text(moves) => board.apply_uci(&moves[ply]),
        }
    }

    /// The UCI text of move `ply`.
    pub(crate) fn uci(&self, ply: usize) -> String {
        match &self.moves {
            RecordMoves::Codes(codes) => {
                move_code::to_uci(codes[ply]).expect("decoded records hold valid move codes")
            }
            RecordMoves::Text(moves) => moves[ply].clone(),
        }
    }

    /// The [`move_code`] of move `ply`: [`move_code::UNKNOWN`] for a move
    /// without one.
    pub(crate) fn code(&self, ply: usize) -> u16 {
        match &self.moves {
            RecordMoves::Codes(codes) => codes[ply],
            RecordMoves::Text(moves) => move_code::from_uci(&moves[ply]),
        }
    }

    pub(crate) fn into_stored(self) -> StoredGame {
        let initial_fen = self.fen.unwrap_or_else(|| STANDARD_START_FEN.to_owned());
        let moves = match self.moves {
            RecordMoves::Codes(codes) => codes
                .into_iter()
                .map(|code| move_code::to_uci(code).expect("decoded records hold valid move codes"))
                .collect(),
            RecordMoves::Text(moves) => moves,
        };
        StoredGame {
            game_hash: self.game_hash,
            initial_fen,
            moves,
        }
    }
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
        })
    }

    /// Writes a rewrite of the whole `games.dat` / `games.idx` pair to
    /// synced temp files, keeping the games `keep` accepts under contiguous
    /// new ids; [`Self::install_rewrite`] renames them over the originals.
    /// Purge uses it to drop games, and compaction to drop the dead records
    /// edits leave behind (only records `games.idx` points at are copied).
    ///
    /// The rewrite streams one record at a time and copies each as stored,
    /// re-sealing its CRC when its id changes. Every record is checked on
    /// the way through, so corruption fails the rewrite instead of being
    /// propagated.
    pub(crate) fn prepare_rewrite(
        &self,
        mut keep: impl FnMut(CbdbGameId) -> bool,
    ) -> Result<PendingRewrite> {
        let data_tmp = self.data_path.with_extension("dat.tmp");
        let idx_tmp = self.idx_path.with_extension("idx.tmp");
        let count = self.game_count()?;

        let mut remap = HashMap::new();
        // The fresh `games.dat` streams through a block hasher so the
        // sealed checkpoint (`games.ckp`) can be installed after the
        // renames without re-reading the file.
        let mut idx_in = BufReader::new(File::open(&self.idx_path)?);
        idx_in.seek(SeekFrom::Start(format::HEADER_SIZE as u64))?;
        let mut data_in = BufReader::new(File::open(&self.data_path)?);
        let mut in_offset = u64::MAX;

        let mut data_file =
            crate::games_checkpoint::BlockHasher::new(BufWriter::new(File::create(&data_tmp)?));
        Self::write_data_header(&mut data_file)?;
        let mut idx_file = BufWriter::new(File::create(&idx_tmp)?);
        Self::write_idx_header(&mut idx_file)?;

        let mut stored = Vec::new();
        let mut out_offset = format::HEADER_SIZE as u64;
        let mut next_id: u32 = 0;
        for slot in 0..count {
            let mut entry = [0u8; IDX_ENTRY_SIZE as usize];
            idx_in.read_exact(&mut entry)?;
            let (offset, game_hash) = decode_idx_entry(&entry, slot as usize)?;
            let old_id = CbdbGameId(slot);
            if !keep(old_id) {
                continue;
            }
            if offset != in_offset {
                data_in.seek(SeekFrom::Start(offset))?;
            }
            let context = || format!("game record {slot}");
            if !read_record_bytes(&mut data_in, &mut stored, &context)? {
                return Err(corrupt(
                    &context,
                    &format!("games.dat has no record at offset {offset}"),
                ));
            }
            in_offset = offset + stored.len() as u64;
            check_record(&stored, old_id, &context)?;

            let fresh = CbdbGameId(next_id);
            next_id += 1;
            remap.insert(old_id, fresh);
            if fresh != old_id {
                let end = stored.len() - record::CRC_LEN;
                let crc = record_crc(&stored[..end], fresh);
                stored[end..].copy_from_slice(&crc.to_le_bytes());
            }

            data_file.write_all(&stored)?;
            idx_file.write_all(&encode_idx_entry(out_offset, game_hash))?;
            out_offset += stored.len() as u64;
        }
        data_file.flush()?;
        data_file.get_ref().get_ref().sync_data()?;
        idx_file.flush()?;
        idx_file.get_ref().sync_data()?;
        let (data_len, block_checksums) = data_file.finish()?;
        Ok(PendingRewrite {
            remap,
            data_len,
            block_checksums,
        })
    }

    /// Renames a prepared rewrite over the games pair (`games.dat` first)
    /// and returns its id map. A crash between the renames leaves the
    /// `games.idx` temp behind: journal recovery completes the rename.
    pub(crate) fn install_rewrite(
        &mut self,
        pending: PendingRewrite,
    ) -> Result<HashMap<CbdbGameId, CbdbGameId>> {
        let db_dir = self.data_path.parent();
        // The old claims must not outlive the old bytes, even for a crash
        // between the renames and the fresh claims.
        if let Some(db_dir) = db_dir {
            crate::games_checkpoint::remove(db_dir);
        }
        std::fs::rename(self.data_path.with_extension("dat.tmp"), &self.data_path)?;
        std::fs::rename(self.idx_path.with_extension("idx.tmp"), &self.idx_path)?;

        // Claims for the freshly rewritten pair; best-effort — a failed
        // update removes the checkpoint instead of leaving stale claims.
        if let Some(db_dir) = db_dir {
            let idx_len = std::fs::metadata(&self.idx_path)?.len();
            crate::games_checkpoint::store_claims(
                db_dir,
                pending.data_len,
                idx_len,
                pending.block_checksums,
            );
        }
        Ok(pending.remap)
    }

    /// Bytes of `games.dat` no game points at any more (records edits
    /// replaced). Reads every record.
    pub(crate) fn reclaimable_bytes(&self) -> Result<u64> {
        let mut records = self.records(CbdbGameId(0), CbdbGameId(u32::MAX))?;
        let mut live = 0u64;
        while let Some(record) = records.next() {
            record?;
            live += records.last_extent().1;
        }
        let payload = std::fs::metadata(&self.data_path)?
            .len()
            .saturating_sub(format::HEADER_SIZE as u64);
        Ok(payload.saturating_sub(live))
    }

    /// Game `id`'s `games.idx` entry: `(record offset, identity hash)`.
    /// Edits journal it before replacing it.
    pub(crate) fn idx_entry(&self, id: CbdbGameId) -> Result<(u64, u64)> {
        if id.0 >= self.game_count()? {
            return Err(crate::ChessBrowserError::Other(format!("Game {} not found", id.0)));
        }
        read_idx_entry(&mut File::open(&self.idx_path)?, id)
    }

    /// Stores a new version of game `id` (new mainline, starting position
    /// and/or identity hash) without rewriting anything else: the record is
    /// appended to `games.dat`, which is synced, and then the game's
    /// `games.idx` entry is pointed at it and synced. The previous record
    /// stays in place as dead space until the next purge.
    ///
    /// A crash between the two steps leaves the old entry and a harmless
    /// unreferenced tail; journal recovery truncates it.
    pub fn relocate_game(
        &mut self,
        id: CbdbGameId,
        initial_fen: &str,
        moves: &[String],
        game_hash: u64,
    ) -> Result<()> {
        if id.0 >= self.game_count()? {
            return Err(crate::ChessBrowserError::Other(format!("Game {} not found", id.0)));
        }
        let mut buf = Vec::new();
        encode_record(&mut buf, id, initial_fen, moves.iter().map(String::as_str))?;

        let mut data = OpenOptions::new().append(true).open(&self.data_path)?;
        let offset = data.metadata()?.len();
        data.write_all(&buf)?;
        data.sync_data()?;
        write_idx_entry(&self.idx_path, id, offset, game_hash)?;

        if let Some(db_dir) = self.data_path.parent() {
            crate::games_checkpoint::extend_after_append(db_dir);
        }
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

        let mut idx_file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(&self.idx_path)?;
        let (data_offset, current_hash) = read_idx_entry(&mut idx_file, id)?;
        if current_hash != old_hash {
            return Err(crate::ChessBrowserError::DatabaseCorrupt(format!(
                "games.idx entry {} holds hash {current_hash:#x}, expected {old_hash:#x}",
                id.0
            )));
        }

        let entry = encode_idx_entry(data_offset, new_hash);
        idx_file.seek(SeekFrom::Start(idx_slot(id)))?;
        idx_file.write_all(&entry)?;
        idx_file.flush()?;
        idx_file.sync_data()?;
        Ok(())
    }

    /// Physically removes games and renumbers the survivors so ids stay
    /// contiguous (`0..N`), in one step: [`Self::prepare_rewrite`] then
    /// [`Self::install_rewrite`]. (`Database::purge_deleted` journals
    /// between the two.) Returns the old id -> new id map for every
    /// surviving game.
    #[cfg(test)]
    pub fn purge_games(
        &mut self,
        deleted: &HashSet<CbdbGameId>,
    ) -> Result<HashMap<CbdbGameId, CbdbGameId>> {
        let pending = self.prepare_rewrite(|id| !deleted.contains(&id))?;
        self.install_rewrite(pending)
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
            buf: Vec::new(),
        })
    }

    /// Opens a sequential scan over the records of games `[start, end)`.
    /// Records are read in id order, so a scan over records stored that way
    /// (all of them, apart from edited games) reads `games.dat` front to
    /// back.
    pub(crate) fn records(&self, start: CbdbGameId, end: CbdbGameId) -> Result<RecordIter> {
        let count = self.game_count()?;
        let start = start.0.min(count);
        let end = end.0.min(count).max(start);

        let mut idx_file = File::open(&self.idx_path)?;
        idx_file.seek(SeekFrom::Start(idx_slot(CbdbGameId(start))))?;
        Ok(RecordIter {
            data: BufReader::new(File::open(&self.data_path)?),
            idx: BufReader::new(idx_file),
            pos: u64::MAX,
            next_id: start,
            end,
            buf: Vec::new(),
        })
    }

    /// Every game in memory at once. Test-only: production paths stream
    /// (see [`Self::records`]) because this materializes the whole
    /// database.
    #[cfg(test)]
    pub fn read_all_games(&self) -> Result<Vec<StoredGame>> {
        self.records(CbdbGameId(0), CbdbGameId(u32::MAX))?
            .map(|record| record.map(GameRecord::into_stored))
            .collect()
    }
}

/// Random-access reader over the games pair that keeps both files open
/// across reads (see [`Storage::reader`]). Each read is two seeks and
/// usually two reads; [`Storage::read_game`] additionally opens and closes
/// both files every time.
pub(crate) struct GameReader {
    idx: File,
    dat: File,
    count: u32,
    buf: Vec<u8>,
}

impl GameReader {
    /// Reads game `id`'s record, or `None` when the id is past the end.
    pub(crate) fn read_record(&mut self, id: CbdbGameId) -> Result<Option<GameRecord>> {
        if id.0 >= self.count {
            return Ok(None);
        }
        let (offset, game_hash) = read_idx_entry(&mut self.idx, id)?;
        let context = || format!("game record {} at offset {offset}", id.0);
        read_record_at(&mut self.dat, offset, &mut self.buf, &context)?;
        let (fen, moves) = decode_record(&self.buf, id, &context)?;
        Ok(Some(GameRecord {
            id,
            game_hash,
            fen,
            moves,
        }))
    }

    /// Reads game `id`, or `None` when the id is past the end.
    pub(crate) fn read_game(&mut self, id: CbdbGameId) -> Result<Option<StoredGame>> {
        Ok(self.read_record(id)?.map(GameRecord::into_stored))
    }
}

/// Sequential reader over a range of game records in id order (see
/// [`Storage::records`]). `games.dat` is read straight through while
/// records follow each other, and seeks only to reach a relocated one.
pub(crate) struct RecordIter {
    data: BufReader<File>,
    idx: BufReader<File>,
    /// Position of `data`, `u64::MAX` before the first read.
    pos: u64,
    next_id: u32,
    end: u32,
    buf: Vec<u8>,
}

impl RecordIter {
    /// Offset and size of the record read last (for `verify` and storage
    /// statistics).
    pub(crate) fn last_extent(&self) -> (u64, u64) {
        let size = self.buf.len() as u64;
        (self.pos - size, size)
    }

    fn read_next(&mut self) -> Result<GameRecord> {
        let id = CbdbGameId(self.next_id);
        let mut entry = [0u8; IDX_ENTRY_SIZE as usize];
        self.idx.read_exact(&mut entry)?;
        let (offset, game_hash) = decode_idx_entry(&entry, id.0 as usize)?;
        if offset != self.pos {
            self.data.seek(SeekFrom::Start(offset))?;
        }
        let context = || format!("game record {}", id.0);
        if !read_record_bytes(&mut self.data, &mut self.buf, &context)? {
            return Err(corrupt(&context, &format!("games.dat has no record at offset {offset}")));
        }
        self.pos = offset + self.buf.len() as u64;
        let (fen, moves) = decode_record(&self.buf, id, &context)?;
        self.next_id += 1;
        Ok(GameRecord {
            id,
            game_hash,
            fen,
            moves,
        })
    }
}

impl Iterator for RecordIter {
    type Item = Result<GameRecord>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.next_id >= self.end {
            return None;
        }
        let record = self.read_next();
        if record.is_err() {
            // Positions are unknown after a failed read: stop here.
            self.next_id = self.end;
        }
        Some(record)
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
        encode_record(
            &mut self.buffer,
            id,
            initial_fen,
            moves.iter().map(|m| m.uci.as_str()),
        )?;

        let offset = self.current_data_offset;
        self.data_file.write_all(&self.buffer)?;
        self.current_data_offset += self.buffer.len() as u64;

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
        let path = dir.join(format!("s_{}_{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    const STD_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
    const CUSTOM_FEN: &str = "4k3/8/8/8/8/8/4P3/4K3 w - - 0 1";

    fn game_moves(ucis: &[String]) -> Vec<GameMove> {
        ucis.iter().map(|uci| GameMove { uci: uci.clone() }).collect()
    }

    fn strings(ucis: &[&str]) -> Vec<String> {
        ucis.iter().map(|s| s.to_string()).collect()
    }

    fn append(storage: &mut Storage, games: &[(&str, Vec<String>, u64)]) {
        let start = storage.game_count().unwrap();
        let mut appender = storage.begin_append().unwrap();
        for (i, (fen, moves, hash)) in games.iter().enumerate() {
            appender
                .write_game(CbdbGameId(start + i as u32), fen, &game_moves(moves), *hash)
                .unwrap();
        }
        appender.finish().unwrap();
    }

    fn appender_write(storage: &mut Storage, games: &[(CbdbGameId, u64)]) {
        let mut appender = storage.begin_append().unwrap();
        for (id, hash) in games {
            appender.write_game(*id, STD_FEN, &[], *hash).unwrap();
        }
        appender.finish().unwrap();
    }

    fn long_moves(n: usize) -> Vec<String> {
        (0..n)
            .map(|i| if i % 2 == 0 { "g1f3" } else { "g8f6" }.to_string())
            .collect()
    }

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
        appender_write(&mut storage, &[(CbdbGameId(0), 0x1234)]);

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
    fn range_iterator_reads_only_its_ids() {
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
            .records(CbdbGameId(1), CbdbGameId(3))
            .unwrap()
            .map(|game| game.unwrap().id)
            .collect();
        assert_eq!(ids, vec![CbdbGameId(1), CbdbGameId(2)]);
        assert_eq!(storage.records(CbdbGameId(3), CbdbGameId(9)).unwrap().count(), 0);

        let _ = std::fs::remove_dir_all(&path);
    }

    /// Every kind of game reads back exactly as written through every read
    /// path: coded moves, text moves (a move without a code), standard and
    /// custom starts, empty games.
    #[test]
    fn records_roundtrip_every_shape() {
        let path = temp_path();
        let mut storage = Storage::open(&path).unwrap();
        let games = vec![
            (STD_FEN, strings(&["e2e4", "e7e5", "e1g1", "a7a8q"]), 0xA0),
            (STD_FEN, strings(&["e2e4", "P@e5", "e7e8Q"]), 0xA1),
            (CUSTOM_FEN, strings(&["e2e4", "e8d7"]), 0xA2),
            (STD_FEN, Vec::new(), 0xA3),
            (CUSTOM_FEN, Vec::new(), 0xA4),
            (STD_FEN, long_moves(600), 0xA5),
        ];
        append(&mut storage, &games);

        let all = storage.read_all_games().unwrap();
        let mut reader = storage.reader().unwrap();
        for (i, (fen, moves, hash)) in games.iter().enumerate() {
            for game in [&all[i], &reader.read_game(CbdbGameId(i as u32)).unwrap().unwrap()] {
                assert_eq!(game.initial_fen, *fen, "game {i}");
                assert_eq!(&game.moves, moves, "game {i}");
                assert_eq!(game.game_hash, *hash);
            }
            let record = reader.read_record(CbdbGameId(i as u32)).unwrap().unwrap();
            assert_eq!(record.fen.is_some(), *fen != STD_FEN);
            assert_eq!(matches!(record.moves, RecordMoves::Text(_)), i == 1);
            assert_eq!(record.move_count(), moves.len());
            for (ply, uci) in moves.iter().enumerate() {
                assert_eq!(&record.uci(ply), uci);
                assert_eq!(record.code(ply), move_code::from_uci(uci));
            }
        }
        assert!(reader.read_game(CbdbGameId(games.len() as u32)).unwrap().is_none());

        // An 80-ply game from the standard start: 2 bytes per move, one
        // flags byte, a 2-byte length and the CRC.
        let mut buf = Vec::new();
        let moves = long_moves(80);
        encode_record(&mut buf, CbdbGameId(7), STD_FEN, moves.iter().map(String::as_str))
            .unwrap();
        assert_eq!(buf.len(), 2 + 1 + 160 + 4);

        let _ = std::fs::remove_dir_all(&path);
    }

    /// Replaying a record plays the same moves as replaying its text.
    #[test]
    fn record_replay_matches_text_replay() {
        let path = temp_path();
        let mut storage = Storage::open(&path).unwrap();
        let moves = strings(&[
            "e2e4", "d7d5", "e4d5", "g8f6", "f1b5", "c8d7", "b5d7", "b8d7", "g1f3", "e7e6", "e1g1",
        ]);
        append(&mut storage, &[(STD_FEN, moves.clone(), 1)]);
        let record = storage.reader().unwrap().read_record(CbdbGameId(0)).unwrap().unwrap();
        let mut by_code = record.start_board().unwrap();
        let mut by_text = BoardState::new(Some(STD_FEN)).unwrap();
        for (ply, uci) in moves.iter().enumerate() {
            record.apply(&mut by_code, ply).unwrap();
            by_text.apply_uci(uci).unwrap();
            assert_eq!(by_code.hash(), by_text.hash(), "ply {ply}");
        }
        let _ = std::fs::remove_dir_all(&path);
    }

    /// Flipping a record byte, or pointing an entry at another game's
    /// record, surfaces as a typed corruption error, not silent garbage.
    #[test]
    fn corrupted_or_misdirected_records_are_detected() {
        let path = temp_path();
        let mut storage = Storage::open(&path).unwrap();
        append(
            &mut storage,
            &[(CUSTOM_FEN, strings(&["e2e4"]), 0x1111), (STD_FEN, long_moves(40), 0x2222)],
        );
        let is_corrupt = |storage: &Storage, id| {
            matches!(
                storage.read_game(CbdbGameId(id)),
                Err(crate::ChessBrowserError::DatabaseCorrupt(_))
            )
        };

        // Game 1's entry pointing at game 0's record: same bytes, wrong id.
        let (offset0, _) = storage.idx_entry(CbdbGameId(0)).unwrap();
        let (offset1, hash1) = storage.idx_entry(CbdbGameId(1)).unwrap();
        write_idx_entry(&path.join("games.idx"), CbdbGameId(1), offset0, hash1).unwrap();
        assert!(is_corrupt(&storage, 1));
        write_idx_entry(&path.join("games.idx"), CbdbGameId(1), offset1, hash1).unwrap();
        assert!(!is_corrupt(&storage, 1));

        let data_path = path.join("games.dat");
        let mut bytes = std::fs::read(&data_path).unwrap();
        bytes[offset0 as usize + 5] ^= 0xFF;
        std::fs::write(&data_path, &bytes).unwrap();
        assert!(is_corrupt(&storage, 0));
        assert!(!is_corrupt(&storage, 1));

        // A truncated tail is reported, not read past.
        bytes.truncate(bytes.len() - 3);
        std::fs::write(&data_path, &bytes).unwrap();
        assert!(is_corrupt(&storage, 1));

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

    /// A v4 games pair (component version 1) is refused as older, pointing
    /// at `migrate`; nothing is rewritten.
    #[test]
    fn v4_games_pair_is_rejected_as_older() {
        let path = temp_path();
        let mut header = Header::new(format::component::STORAGE_DATA);
        header.component_version = 1;
        std::fs::write(path.join("games.dat"), header.encode()).unwrap();
        let mut header = Header::new(format::component::STORAGE_INDEX);
        header.component_version = 1;
        std::fs::write(path.join("games.idx"), header.encode()).unwrap();
        let before = std::fs::read(path.join("games.dat")).unwrap();

        let err = Storage::open(&path).err().expect("v4 pair must not open");
        assert!(
            matches!(err, crate::ChessBrowserError::IncompatibleVersion { found: 1, supported: 2 }),
            "unexpected error: {err}"
        );
        assert_eq!(std::fs::read(path.join("games.dat")).unwrap(), before);

        let _ = std::fs::remove_dir_all(&path);
    }

    /// Relocating a game appends its new record and repoints one entry:
    /// other records keep their bytes, the old one becomes reclaimable, and
    /// every reader follows the entry.
    #[test]
    fn relocate_appends_and_repoints_one_entry() {
        let path = temp_path();
        let mut storage = Storage::open(&path).unwrap();
        append(
            &mut storage,
            &[
                (STD_FEN, long_moves(60), 0xA0),
                (STD_FEN, long_moves(70), 0xA1),
                (STD_FEN, long_moves(80), 0xA2),
            ],
        );
        let dat_before = std::fs::read(path.join("games.dat")).unwrap();
        assert_eq!(storage.reclaimable_bytes().unwrap(), 0);
        let (old_offset, _) = storage.idx_entry(CbdbGameId(1)).unwrap();
        let old_size = {
            let mut reader = storage.records(CbdbGameId(1), CbdbGameId(2)).unwrap();
            reader.next().unwrap().unwrap();
            reader.last_extent().1
        };

        let edited = strings(&["d2d4", "d7d5"]);
        storage
            .relocate_game(CbdbGameId(1), CUSTOM_FEN, &edited, 0xB1)
            .unwrap();

        let dat_after = std::fs::read(path.join("games.dat")).unwrap();
        assert_eq!(dat_after[..dat_before.len()], dat_before[..], "nothing rewritten");
        assert_eq!(storage.idx_entry(CbdbGameId(1)).unwrap(), (dat_before.len() as u64, 0xB1));
        assert_ne!(old_offset, dat_before.len() as u64);
        assert_eq!(storage.reclaimable_bytes().unwrap(), old_size);

        let all = storage.read_all_games().unwrap();
        assert_eq!(all[0].moves, long_moves(60));
        assert_eq!(all[1].moves, edited);
        assert_eq!(all[1].initial_fen, CUSTOM_FEN);
        assert_eq!(all[1].game_hash, 0xB1);
        assert_eq!(all[2].moves, long_moves(80));
        let ids: Vec<u32> = storage
            .records(CbdbGameId(1), CbdbGameId(3))
            .unwrap()
            .map(|r| r.unwrap().id.0)
            .collect();
        assert_eq!(ids, vec![1, 2]);

        assert!(storage.relocate_game(CbdbGameId(3), STD_FEN, &[], 0).is_err());

        // A full rewrite drops the dead record and keeps every game.
        let pending = storage.prepare_rewrite(|_| true).unwrap();
        let remap = storage.install_rewrite(pending).unwrap();
        assert!(remap.iter().all(|(old, new)| old == new));
        assert_eq!(storage.reclaimable_bytes().unwrap(), 0);
        let compacted = std::fs::read(path.join("games.dat")).unwrap();
        assert_eq!(compacted.len() as u64, dat_after.len() as u64 - old_size);
        let again = storage.read_all_games().unwrap();
        for (a, b) in all.iter().zip(&again) {
            assert_eq!(
                (a.game_hash, &a.initial_fen, &a.moves),
                (b.game_hash, &b.initial_fen, &b.moves)
            );
        }

        let _ = std::fs::remove_dir_all(&path);
    }

    #[test]
    fn test_purge_games_compacts_and_renumbers() {
        let path = temp_path();
        let mut storage = Storage::open(&path).unwrap();
        append(
            &mut storage,
            &[
                (STD_FEN, long_moves(10), 0x1111),
                (STD_FEN, long_moves(20), 0x2222),
                (CUSTOM_FEN, strings(&["e2e4"]), 0x3333),
            ],
        );
        // An edited game is purged from its relocated record.
        storage
            .relocate_game(CbdbGameId(2), CUSTOM_FEN, &strings(&["e2e3"]), 0x3334)
            .unwrap();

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
        assert_eq!(storage.reclaimable_bytes().unwrap(), 0);

        // The renumbered survivor was re-sealed under its new id.
        let survivor = storage.read_game(CbdbGameId(1)).unwrap().unwrap();
        assert_eq!(survivor.game_hash, 0x3334);
        assert_eq!(survivor.moves, strings(&["e2e3"]));
        assert_eq!(survivor.initial_fen, CUSTOM_FEN);

        // A fresh append continues the compacted sequence.
        appender_write(&mut storage, &[(CbdbGameId(2), 0x4444)]);
        assert_eq!(storage.game_count().unwrap(), 3);
        assert_eq!(
            storage.read_game(CbdbGameId(2)).unwrap().unwrap().game_hash,
            0x4444
        );

        let _ = std::fs::remove_dir_all(&path);
    }

    /// A corrupted record fails the rewrite instead of being copied on, and
    /// the original pair stays in place.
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

        let err = storage.prepare_rewrite(|_| true).err().unwrap();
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

    #[test]
    fn varints_roundtrip_and_reject_overlong_input() {
        for value in [0u64, 1, 127, 128, 300, 16_383, 16_384, u64::from(u32::MAX), u64::MAX] {
            let mut buf = Vec::new();
            push_varint(&mut buf, value);
            assert_eq!(buf.len() as u64, varint_len(value));
            assert_eq!(parse_varint(&buf), Some((value, buf.len())));
            assert_eq!(parse_varint(&buf[..buf.len() - 1]), None);
        }
        assert_eq!(parse_varint(&[0x80; 11]), None);
    }
}
