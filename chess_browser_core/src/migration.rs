//! In-place migration of database directories into the current format era.
//!
//! Two sources are supported, both migrated straight to
//! [`crate::format::CURRENT_VERSION`]: legacy v3 (the last flat-header
//! format) and v4. Games keep their ids, moves and identity hashes, so the
//! migration never replays games; it re-encodes their records:
//!
//! * `games.dat` is rewritten with current records (2-byte move codes, no
//!   stored standard start, CRC-32 seeded with the game id), and `games.idx`
//!   with the new offsets and the old hashes.
//! * v3 only: every mask segment `.dat`/`.idx` swaps its flat 8-byte header
//!   for the sealed 32-byte header; payloads are copied verbatim while their
//!   checksum is computed. The legacy exact-position index is deleted and
//!   flagged stale — the next board search rebuilds it from the games pair.
//!   (v4 index segments need nothing here: game ids do not change, and an
//!   exact index older than this build is dropped and rebuilt on open.)
//!
//! Steps are ordered so an interrupted run can simply be rerun (see the
//! notes on each stage): temp files are rebuilt from scratch, renames
//! happen only after both temps are complete and fsynced, and a partially
//! applied state (`games.dat` already current, `games.idx` not) is detected
//! and completed on the next run.
//!
//! v1/v2 databases cannot be migrated: their layout predates the current
//! storage code, so the only path forward is re-importing the source PGNs.

use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use xxhash_rust::xxh3::Xxh3;

use crate::{ChessBrowserError, Result, format, types::CbdbGameId};

/// Oldest legacy format version this migrator can upgrade.
pub const MIN_MIGRATABLE_VERSION: u16 = 3;

/// Size of a legacy v3 `games.idx` entry (data offset + identity hash).
const LEGACY_IDX_ENTRY_SIZE: u64 = 16;

/// What a migration (or dry run) found in the database directory.
#[derive(Debug, Clone)]
pub struct MigrationPlan {
    /// Format era being upgraded from (e.g. 3).
    pub from_version: u16,
    /// Header-bearing files inspected.
    pub files_scanned: usize,
    /// Files that need their bytes rewrapped (records, entries or headers).
    pub files_to_rewrite: usize,
    /// Game records that will be re-framed (one per stored game).
    pub game_records: u64,
    /// Bytes reclaimed or added across all rewrites (negative = growth).
    pub estimated_bytes_delta: i64,
}

/// Result of [`migrate`].
#[derive(Debug, Clone)]
pub enum MigrationOutcome {
    /// Every retained file already carries the current format; nothing was
    /// modified.
    AlreadyCurrent { version: u16 },
    /// The database was upgraded; see the embedded report for details.
    Migrated(Box<MigrationReport>),
}

/// What [`migrate`] actually did.
#[derive(Debug, Clone)]
pub struct MigrationReport {
    pub from_version: u16,
    pub files_scanned: usize,
    /// Games whose records were re-framed inside `games.dat`.
    pub game_records_rewritten: u64,
    /// Segment/index files reheaded or rebuilt (excluding the games pair).
    pub files_rewritten: usize,
    pub bytes_written: u64,
}

/// Reads the format era of a database directory from its `games.dat` header.
///
/// Returns the legacy version number for pre-component databases, 4 for a
/// v4 games pair, [`crate::format::CURRENT_VERSION`] when the games pair is
/// current, or `CURRENT_VERSION + 1` for files written by a newer build
/// (display sentinel; opening such databases fails with a typed error).
pub fn detect_format_version(db_path: &Path) -> Result<u16> {
    require_db_components(db_path)?;
    let mut file = File::open(games_dat(db_path))?;
    match format::peek_header(&mut file) {
        Ok(format::RawHeader::Legacy { version }) => Ok(version),
        Ok(format::RawHeader::Current(header)) => {
            let supported = format::component_version::current(header.component_id);
            if header.epoch > format::MAX_SUPPORTED_EPOCH
                || supported.is_some_and(|v| v < header.component_version)
            {
                Ok(format::CURRENT_VERSION + 1)
            } else if supported.is_some_and(|v| v > header.component_version) {
                // games.dat component version 1 is all v4 knew.
                Ok(4)
            } else {
                Ok(format::CURRENT_VERSION)
            }
        }
        // A layout epoch this build does not know: written by a newer build.
        Err(ChessBrowserError::IncompatibleVersion { .. }) => Ok(format::CURRENT_VERSION + 1),
        Err(e) => Err(e),
    }
}

/// Scans the database and reports what a migration would do, touching
/// nothing.
pub fn dry_run(db_path: &Path) -> Result<MigrationPlan> {
    require_db_components(db_path)?;
    check_newer_build(db_path)?;
    scan(db_path)
}

/// Errors with the standard "upgrade chess_browser" message when the
/// database was written by a newer build.
fn check_newer_build(db_path: &Path) -> Result<()> {
    let detected = detect_format_version(db_path)?;
    if detected > format::CURRENT_VERSION {
        return Err(ChessBrowserError::Other(format!(
            "database was written by a newer build (format v{detected} > v{}); \
             upgrade chess_browser before migrating",
            format::CURRENT_VERSION
        )));
    }
    Ok(())
}

/// Migrates a v3 or v4 database directory to the current format, in place.
///
/// Every stage is rerun-safe: a crash mid-way leaves a state the next run
/// detects and completes (or cleans up) without data loss. See the individual
/// stage functions for the recovery rules.
pub fn migrate(db_path: &Path) -> Result<MigrationOutcome> {
    migrate_with_observer(db_path, None, None)
}

/// Like [`migrate`] but supports cooperative cancellation between work units
/// and reports [`crate::OperationProgress`] updates for both stages.
pub fn migrate_with_observer(
    db_path: &Path,
    cancel: Option<&std::sync::atomic::AtomicBool>,
    mut progress: Option<&mut dyn FnMut(crate::OperationProgress)>,
) -> Result<MigrationOutcome> {
    use std::sync::atomic::Ordering;

    require_db_components(db_path)?;
    check_newer_build(db_path)?;
    // An operation interrupted under an older build is settled first, the
    // way opening the database would, so the rewrite starts from a
    // consistent pair. (Recovery of v4 operations does not decode records.)
    if crate::journal::Journal::path(db_path).exists() {
        let guard = crate::lock::DbLock::acquire(db_path, true)?;
        let result = crate::journal::recover_if_needed(db_path);
        drop(guard);
        result?;
    }
    let _lock = lock_db(db_path)?;

    let cancelled = || cancel.is_some_and(|flag| flag.load(Ordering::Relaxed));

    let plan = scan(db_path)?;
    if plan.files_to_rewrite == 0 {
        return Ok(MigrationOutcome::AlreadyCurrent {
            version: plan.from_version,
        });
    }

    let mut report = MigrationReport {
        from_version: plan.from_version,
        files_scanned: plan.files_scanned,
        game_records_rewritten: 0,
        files_rewritten: 0,
        bytes_written: 0,
    };

    // Stage 1: games.dat + games.idx (order matters; see migrate_games_pair).
    if cancelled() {
        return Err(ChessBrowserError::Other("Migration cancelled".into()));
    }
    if let Some(progress) = progress.as_deref_mut() {
        progress(
            crate::OperationProgress::new("records", "Rewriting game records")
                .with_counts(0, Some(plan.game_records)),
        );
    }
    let records_total = legacy_or_current_game_count(db_path)?;
    let outcome = migrate_games_pair(db_path, cancel, records_total, &mut progress);
    let (records, bytes) = outcome?;
    report.game_records_rewritten += records;
    report.bytes_written += bytes;

    // Stage 2 (v3 only): index segments. The legacy exact index is dropped
    // and flagged stale (its payload differs from the current layout); mask
    // segments are reheaded in place, independently atomically, so
    // interruption anywhere is healed by rerunning.
    if cancelled() {
        return Err(ChessBrowserError::Other("Migration cancelled".into()));
    }
    if legacy_segments(&exact_dir(db_path))? {
        reset_exact_index(db_path)?;
    }

    let segment_paths = segment_files(&mask_dir(db_path))?;
    let segment_total = segment_paths.len() as u64;
    for (seen, path) in segment_paths.iter().enumerate() {
        if cancelled() {
            return Err(ChessBrowserError::Other("Migration cancelled".into()));
        }
        if let Some(progress) = progress.as_deref_mut() {
            progress(
                crate::OperationProgress::new("segments", "Reheading index segments")
                    .with_counts(seen as u64, Some(segment_total)),
            );
        }
        if rehead_segment(path)? {
            report.files_rewritten += 1;
            report.bytes_written += fs::metadata(path)?.len();
        }
    }

    // The pair was rewritten wholesale: install fresh checkpoint claims
    // (best-effort — a failure simply leaves the database without one).
    crate::games_checkpoint::rebuild(db_path);

    Ok(MigrationOutcome::Migrated(Box::new(report)))
}

/// Validates required components exist before anything else runs.
fn require_db_components(db_path: &Path) -> Result<()> {
    if !db_path.is_dir() {
        return Err(ChessBrowserError::Other(format!(
            "Database does not exist: {}",
            db_path.display()
        )));
    }
    for name in ["games.dat", "games.idx", "metadata.db"] {
        let file = db_path.join(name);
        match fs::metadata(&file) {
            Ok(metadata) if metadata.is_file() => {}
            Ok(_) => {
                return Err(ChessBrowserError::DatabaseCorrupt(format!(
                    "Database component is not a file: {}",
                    file.display()
                )));
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Err(ChessBrowserError::DatabaseCorrupt(format!(
                    "Database is missing required file: {}",
                    file.display()
                )));
            }
            Err(e) => return Err(e.into()),
        }
    }
    Ok(())
}

/// Same advisory lock the lazy index rebuild takes, so a migration never
/// runs concurrently with a rebuild or another migration.
fn lock_db(db_path: &Path) -> Result<File> {
    use fs2::FileExt;
    let lock = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(db_path.join("indexes.lock"))?;
    lock.lock_exclusive()?;
    Ok(lock)
}

// ---------------------------------------------------------------------------
// Scanning
// ---------------------------------------------------------------------------

/// Classification of one header-bearing file during a scan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FileState {
    /// Current generation, nothing to do.
    Current,
    /// Legacy flat header at a migratable version.
    Legacy,
    /// Component header at a version older than this build's that the
    /// migrator rewrites (the v4 games pair).
    Older,
    /// Wrong component id or an unsupported version.
    Incompatible,
}

/// Rejects databases older than the migratable floor with an actionable
/// message, mirroring the historical v1/v2 behavior.
fn check_migratable_version(version: u16) -> Result<()> {
    if version < MIN_MIGRATABLE_VERSION {
        return Err(ChessBrowserError::Other(format!(
            "database uses format v{version}; migrating pre-v{MIN_MIGRATABLE_VERSION}              databases is not supported — re-import the source PGN files into a \
             new database"
        )));
    }
    Ok(())
}

fn classify(path: &Path, expected_component: Option<u16>) -> Result<FileState> {
    let mut file = File::open(path)?;
    let header = match format::peek_header(&mut file) {
        Ok(header) => header,
        // Unknown layout epoch (newer build): never ours to rewrite.
        Err(ChessBrowserError::IncompatibleVersion { .. }) => return Ok(FileState::Incompatible),
        Err(e) => return Err(e),
    };
    match header {
        format::RawHeader::Current(header) => {
            let supported = format::component_version::current(header.component_id);
            let ok_component = expected_component.is_none_or(|id| header.component_id == id);
            let ok_epoch = header.epoch <= format::MAX_SUPPORTED_EPOCH;
            let ok_version = supported.is_some_and(|v| v >= header.component_version);
            if !(ok_component && ok_epoch && ok_version) {
                Ok(FileState::Incompatible)
            } else if supported != Some(header.component_version)
                && is_migrated_component(header.component_id)
            {
                Ok(FileState::Older)
            } else {
                // Index segments older than this build are not rewritten:
                // opening the database drops and rebuilds them.
                Ok(FileState::Current)
            }
        }
        format::RawHeader::Legacy { version } => {
            check_migratable_version(version)?;
            if version <= format::LEGACY_MAX_VERSION {
                Ok(FileState::Legacy)
            } else {
                Ok(FileState::Incompatible)
            }
        }
    }
}

fn scan(db_path: &Path) -> Result<MigrationPlan> {
    let mut files_scanned = 0usize;
    let mut files_to_rewrite = 0usize;
    let mut incompatible = 0usize;

    macro_rules! note {
        ($state:expr) => {{
            files_scanned += 1;
            match $state {
                FileState::Current => {}
                FileState::Legacy | FileState::Older => files_to_rewrite += 1,
                FileState::Incompatible => incompatible += 1,
            }
        }};
    }

    // games pair drives the reported source version.
    let dat_state = classify(&games_dat(db_path), Some(format::component::STORAGE_DATA))?;
    let from_version = detect_format_version(db_path)?;
    note!(dat_state);

    // games.idx may be empty (legacy) — still counts as legacy state.
    let idx_state = idx_file_state(db_path)?;
    note!(idx_state);

    let game_records = legacy_or_current_game_count(db_path)?;

    for dir in [exact_dir(db_path), mask_dir(db_path)] {
        for path in segment_files(&dir)? {
            let state = classify(&path, None)?;
            note!(state);
        }
    }

    if incompatible > 0 {
        return Err(ChessBrowserError::Other(format!(
            "database contains {incompatible} file(s) this migrator cannot handle \
             (wrong component or written by a different build)"
        )));
    }

    Ok(MigrationPlan {
        from_version,
        files_scanned,
        files_to_rewrite,
        game_records,
        // Current records take about 170 bytes for an 80-ply game: about
        // half of a v4 record, and a v3 record plus 8 bytes per index entry.
        // v3 segment headers grow by 24 bytes. Good enough for a dry run.
        estimated_bytes_delta: match dat_state {
            FileState::Older => -(game_records as i64 * 150),
            FileState::Legacy => {
                game_records as i64 * 8 + segment_files(&mask_dir(db_path))?.len() as i64 * 24
            }
            _ => 0,
        },
    })
}

/// State of `games.idx`: legacy DBs ship it as *bare* 16-byte entries with
/// no header at all (possibly zero-length), so a missing magic is the
/// legacy signature here rather than corruption. Current and v4 DBs always
/// carry the component header.
fn idx_file_state(db_path: &Path) -> Result<FileState> {
    let path = db_path.join("games.idx");
    let len = fs::metadata(&path)?.len();
    if len == 0 {
        return Ok(FileState::Legacy);
    }
    let mut file = File::open(&path)?;
    let mut magic = [0u8; 4];
    if len < 4 || {
        file.read_exact(&mut magic)?;
        magic != format::MAGIC
    } {
        // Bare entry stream.
        if len % LEGACY_IDX_ENTRY_SIZE != 0 {
            return Err(ChessBrowserError::DatabaseCorrupt(format!(
                "games.idx size {len} is not a multiple of {LEGACY_IDX_ENTRY_SIZE}"
            )));
        }
        return Ok(FileState::Legacy);
    }
    match format::Header::decode(&read_full_header(&mut file)?) {
        Ok(header) => {
            let supported = format::component_version::current(header.component_id);
            if header.component_id != format::component::STORAGE_INDEX
                || header.epoch > format::MAX_SUPPORTED_EPOCH
            {
                Ok(FileState::Incompatible)
            } else if supported == Some(header.component_version) {
                Ok(FileState::Current)
            } else if supported.is_some_and(|v| v > header.component_version) {
                Ok(FileState::Older)
            } else {
                Ok(FileState::Incompatible)
            }
        }
        Err(_) => Ok(FileState::Incompatible),
    }
}

/// Components whose older versions this migrator rewrites.
fn is_migrated_component(component_id: u16) -> bool {
    matches!(
        component_id,
        format::component::STORAGE_DATA | format::component::STORAGE_INDEX
    )
}

/// Whether `dir` holds segments with the flat pre-v4 header.
fn legacy_segments(dir: &Path) -> Result<bool> {
    for path in segment_files(dir)? {
        if matches!(
            format::peek_header(&mut File::open(&path)?),
            Ok(format::RawHeader::Legacy { .. })
        ) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Reads the remaining bytes of a 32-byte header after its magic.
fn read_full_header(file: &mut File) -> Result<[u8; format::HEADER_SIZE]> {
    let mut buf = [0u8; format::HEADER_SIZE];
    buf[0..4].copy_from_slice(&format::MAGIC);
    file.read_exact(&mut buf[4..])?;
    Ok(buf)
}

/// Counts games without decoding bodies: current indexes carry a header
/// and 24-byte entries, legacy ones start with bare 16-byte entries.
fn legacy_or_current_game_count(db_path: &Path) -> Result<u64> {
    let idx_len = fs::metadata(db_path.join("games.idx"))?.len();
    if idx_len < 4 {
        return Ok(0);
    }
    let mut f = File::open(db_path.join("games.idx"))?;
    let mut magic = [0u8; 4];
    f.read_exact(&mut magic)?;
    if magic == format::MAGIC {
        Ok(idx_len.saturating_sub(format::HEADER_SIZE as u64) / crate::storage::IDX_ENTRY_SIZE)
    } else {
        Ok(idx_len / LEGACY_IDX_ENTRY_SIZE)
    }
}

// ---------------------------------------------------------------------------
// Stage 1: games.dat / games.idx
// ---------------------------------------------------------------------------

/// Rewrites the games pair into the current format. Returns the number of
/// records rewritten and bytes written.
///
/// Recovery rules (each rerun picks the first matching row). Every rewrite
/// renames `games.dat` before `games.idx`, so a run that died between the
/// two renames leaves a current `games.dat` beside the old index, whose
/// entries still hold the identity hashes:
/// 1. both files current               → nothing to do
/// 2. both legacy (v3)                 → full rewrite through temps + renames
/// 3. both v4 (component version 1)    → full rewrite through temps + renames
/// 4. dat current, idx legacy or v4    → rebuild idx from dat + old hashes
/// 5. anything else                    → impossible by construction; error
fn migrate_games_pair(
    db_path: &Path,
    cancel: Option<&std::sync::atomic::AtomicBool>,
    records_total: u64,
    progress: &mut Option<&mut dyn FnMut(crate::OperationProgress)>,
) -> Result<(u64, u64)> {
    let dat_state = classify(&games_dat(db_path), Some(format::component::STORAGE_DATA))?;
    let idx_state = idx_file_state(db_path)?;

    match (dat_state, idx_state) {
        (FileState::Current, FileState::Current) => Ok((0, 0)),
        (FileState::Legacy, FileState::Legacy) => {
            rewrite_games_pair(db_path, PairSource::Legacy, cancel, records_total, progress)
        }
        (FileState::Older, FileState::Older) => {
            rewrite_games_pair(db_path, PairSource::V4, cancel, records_total, progress)
        }
        // The previous run died between the two renames.
        (FileState::Current, FileState::Legacy | FileState::Older) => {
            rebuild_idx_after_interrupted_migration(db_path).map(|_| (0, 0))
        }
        (FileState::Incompatible, _) => Err(ChessBrowserError::InvalidFormat(
            "games.dat is not a recognizable chess browser database".into(),
        )),
        (_, FileState::Incompatible) => Err(ChessBrowserError::InvalidFormat(
            "games.idx is not a recognizable chess browser index".into(),
        )),
        _ => Err(ChessBrowserError::DatabaseCorrupt(
            "games.dat and games.idx are from different format versions".into(),
        )),
    }
}

/// Where a full games-pair rewrite reads from.
#[derive(Clone, Copy)]
enum PairSource {
    /// v3: flat headers, bare 16-byte index entries, v3 records in id order.
    Legacy,
    /// v4: component version 1 records and 24-byte entries.
    V4,
}

/// Full rewrite path: streams every game into fresh current-format files,
/// then renames them over the originals (`games.dat` first).
fn rewrite_games_pair(
    db_path: &Path,
    source: PairSource,
    cancel: Option<&std::sync::atomic::AtomicBool>,
    records_total: u64,
    progress: &mut Option<&mut dyn FnMut(crate::OperationProgress)>,
) -> Result<(u64, u64)> {
    use std::sync::atomic::Ordering;

    let data_tmp = db_path.join("games.mig.dat.tmp");
    let idx_tmp = db_path.join("games.mig.idx.tmp");
    let _ = fs::remove_file(&data_tmp);
    let _ = fs::remove_file(&idx_tmp);

    let mut records = 0u64;
    {
        let mut games = OldGames::open(db_path, source)?;
        let mut dat = BufWriter::new(File::create(&data_tmp)?);
        dat.write_all(&format::Header::new(format::component::STORAGE_DATA).encode())?;
        let mut idx = BufWriter::new(File::create(&idx_tmp)?);
        idx.write_all(&format::Header::new(format::component::STORAGE_INDEX).encode())?;

        let mut offset = format::HEADER_SIZE as u64;
        let mut buf = Vec::new();
        while let Some((fen, moves, hash)) = games.next_game()? {
            crate::storage::encode_record_for_migration(
                &mut buf,
                CbdbGameId(records as u32),
                &fen,
                &moves,
            )?;
            dat.write_all(&buf)?;
            idx.write_all(&idx_entry(offset, hash))?;
            offset += buf.len() as u64;
            records += 1;
            if records.is_multiple_of(1024) {
                if cancel.is_some_and(|flag| flag.load(Ordering::Relaxed)) {
                    return Err(ChessBrowserError::Other("Migration cancelled".into()));
                }
                if let Some(progress) = progress.as_deref_mut() {
                    progress(
                        crate::OperationProgress::new("records", "Rewriting game records")
                            .with_counts(records, Some(records_total)),
                    );
                }
            }
        }
        if let Some(progress) = progress.as_deref_mut() {
            progress(
                crate::OperationProgress::new("records", "Rewriting game records")
                    .with_counts(records.max(records_total), Some(records_total)),
            );
        }
        dat.flush()?;
        dat.get_ref().sync_all()?;
        idx.flush()?;
        idx.get_ref().sync_all()?;
    }

    // The checkpoint describes the old bytes; it is rebuilt once the
    // migration finishes.
    crate::games_checkpoint::remove(db_path);
    fs::rename(&data_tmp, games_dat(db_path))?;
    fs::rename(&idx_tmp, db_path.join("games.idx"))?;

    let bytes_written =
        fs::metadata(games_dat(db_path))?.len() + fs::metadata(db_path.join("games.idx"))?.len();
    Ok((records, bytes_written))
}

/// A 24-byte `games.idx` entry with its CRC.
fn idx_entry(offset: u64, hash: u64) -> [u8; 24] {
    let mut buf = [0u8; 24];
    buf[0..8].copy_from_slice(&offset.to_le_bytes());
    buf[8..16].copy_from_slice(&hash.to_le_bytes());
    let crc = xxhash_rust::xxh3::xxh3_64(&buf[..16]);
    buf[16..24].copy_from_slice(&crc.to_le_bytes());
    buf
}

/// Reader over the games of a pre-v5 games pair, in id order.
struct OldGames {
    source: PairSource,
    dat: BufReader<File>,
    /// Position of `dat`.
    pos: u64,
    hashes: OldHashes,
    next_id: u64,
}

impl OldGames {
    fn open(db_path: &Path, source: PairSource) -> Result<Self> {
        let header_len = match source {
            PairSource::Legacy => format::LEGACY_HEADER_SIZE,
            PairSource::V4 => format::HEADER_SIZE,
        } as u64;
        let mut dat = BufReader::new(File::open(games_dat(db_path))?);
        dat.seek(SeekFrom::Start(header_len))?;
        Ok(Self {
            source,
            dat,
            pos: header_len,
            hashes: OldHashes::open(db_path)?,
            next_id: 0,
        })
    }

    /// The next game's start position, moves and identity hash.
    fn next_game(&mut self) -> Result<Option<(String, Vec<String>, u64)>> {
        match self.source {
            // v3 records follow each other; the index ends with them.
            PairSource::Legacy => {
                let Some(record) = read_legacy_record(&mut self.dat)? else {
                    return Ok(None);
                };
                let (_, hash) = self.hashes.next_entry()?.ok_or_else(|| {
                    ChessBrowserError::DatabaseCorrupt(
                        "games.idx ran out of entries before games.dat did".into(),
                    )
                })?;
                Ok(Some((record.fen, record.moves, hash)))
            }
            // v4 entries are authoritative: read the record each points at.
            PairSource::V4 => {
                let Some((offset, hash)) = self.hashes.next_entry()? else {
                    return Ok(None);
                };
                if offset != self.pos {
                    self.dat.seek(SeekFrom::Start(offset))?;
                }
                let context = format!("game record {} at offset {offset}", self.next_id);
                let (fen, moves, size) = v1::read_record(&mut self.dat, &context)?
                    .ok_or_else(|| {
                        ChessBrowserError::DatabaseCorrupt(format!(
                            "{context}: games.dat ends before it"
                        ))
                    })?;
                self.pos = offset + size;
                self.next_id += 1;
                Ok(Some((fen, moves, hash)))
            }
        }
    }
}

/// Sequential reader over the entries of a pre-v5 `games.idx`: bare 16-byte
/// `(offset, hash)` entries (v3) or 24-byte entries with a CRC behind the
/// 32-byte header (v4).
struct OldHashes {
    file: BufReader<File>,
    entry_size: usize,
    slot: u64,
}

impl OldHashes {
    fn open(db_path: &Path) -> Result<Self> {
        let path = db_path.join("games.idx");
        let mut file = File::open(&path)?;
        let mut magic = [0u8; 4];
        let current = fs::metadata(&path)?.len() >= 4 && {
            file.read_exact(&mut magic)?;
            magic == format::MAGIC
        };
        let (start, entry_size) = if current {
            (format::HEADER_SIZE as u64, 24)
        } else {
            (0, LEGACY_IDX_ENTRY_SIZE as usize)
        };
        file.seek(SeekFrom::Start(start))?;
        Ok(Self {
            file: BufReader::new(file),
            entry_size,
            slot: 0,
        })
    }

    /// The next `(offset, hash)`, `None` at the end. Checks v4 entry CRCs.
    fn next_entry(&mut self) -> Result<Option<(u64, u64)>> {
        let mut entry = [0u8; 24];
        let entry = &mut entry[..self.entry_size];
        match self.file.read_exact(entry) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
            Err(e) => return Err(e.into()),
        }
        if self.entry_size == 24 {
            let stored = u64::from_le_bytes(entry[16..24].try_into().unwrap());
            if xxhash_rust::xxh3::xxh3_64(&entry[..16]) != stored {
                return Err(ChessBrowserError::DatabaseCorrupt(format!(
                    "games.idx entry {} failed its checksum (data is corrupted)",
                    self.slot
                )));
            }
        }
        self.slot += 1;
        let offset = u64::from_le_bytes(entry[0..8].try_into().unwrap());
        let hash = u64::from_le_bytes(entry[8..16].try_into().unwrap());
        Ok(Some((offset, hash)))
    }
}

/// Completes an interrupted migration where `games.dat` is already current
/// but `games.idx` is not: rebuilds the index from the current dat paired
/// with the old index's hashes.
fn rebuild_idx_after_interrupted_migration(db_path: &Path) -> Result<()> {
    let idx_tmp = db_path.join("games.mig.idx.tmp");
    let _ = fs::remove_file(&idx_tmp);
    build_idx_from_dat_and_old_hashes(db_path, &games_dat(db_path), &idx_tmp)?;
    fs::rename(&idx_tmp, db_path.join("games.idx"))?;
    Ok(())
}

/// Builds a fresh `games.idx` from a current-format dat whose records are in
/// id order (as migrations write it) plus the old index's hash column (both
/// are slot-ordered identically).
fn build_idx_from_dat_and_old_hashes(
    db_path: &Path,
    dat_path: &Path,
    idx_tmp: &Path,
) -> Result<()> {
    let mut hashes = OldHashes::open(db_path)?;
    let mut dst = BufWriter::new(File::create(idx_tmp)?);
    dst.write_all(&format::Header::new(format::component::STORAGE_INDEX).encode())?;

    let mut src = BufReader::new(File::open(dat_path)?);
    src.seek(SeekFrom::Start(format::HEADER_SIZE as u64))?;

    let mut offset = format::HEADER_SIZE as u64;
    let mut buf = Vec::new();
    let mut id = 0u32;
    while let Some(size) = crate::storage::next_record_size(&mut src, CbdbGameId(id), &mut buf)? {
        let (_, hash) = hashes.next_entry()?.ok_or_else(|| {
            ChessBrowserError::DatabaseCorrupt(
                "games.idx ran out of entries while rebuilding the games index".into(),
            )
        })?;
        dst.write_all(&idx_entry(offset, hash))?;
        offset += size;
        id += 1;
    }
    dst.flush()?;
    dst.get_ref().sync_all()?;
    Ok(())
}

struct LegacyRecord {
    fen: String,
    moves: Vec<String>,
}

/// Parses one v3-era record: `id u32 | fen_len u16 | fen | move_count u16 |
/// len-prefixed moves`.
fn read_legacy_record<R: Read>(src: &mut R) -> Result<Option<LegacyRecord>> {
    let mut id_buf = [0u8; 4];
    match src.read_exact(&mut id_buf) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(e.into()),
    }
    let _id = u32::from_le_bytes(id_buf);

    let mut fen_len_buf = [0u8; 2];
    src.read_exact(&mut fen_len_buf)?;
    let fen_len = u16::from_le_bytes(fen_len_buf) as usize;
    let mut fen_buf = vec![0u8; fen_len];
    src.read_exact(&mut fen_buf)?;
    let fen = String::from_utf8(fen_buf)?;

    let mut count_buf = [0u8; 2];
    src.read_exact(&mut count_buf)?;
    let move_count = u16::from_le_bytes(count_buf) as usize;

    let mut moves = Vec::with_capacity(move_count.min(1024));
    for _ in 0..move_count {
        let mut len_byte = [0u8; 1];
        src.read_exact(&mut len_byte)?;
        let mut buf = vec![0u8; len_byte[0] as usize];
        src.read_exact(&mut buf)?;
        moves.push(String::from_utf8(buf)?);
    }

    Ok(Some(LegacyRecord { fen, moves }))
}

/// v4 game records (`games.dat` component version 1), read only to migrate
/// them.
///
/// ```text
/// game_id u32 | flags u8 | fen_len u16 | move_count u16
/// payload_len u32 | stored_len u32 | crc xxh3-64 u64 | payload[stored_len]
/// ```
///
/// The payload is the FEN followed by length-prefixed UCI moves, zstd
/// compressed as a whole when `flags` bit 0 is set. The CRC covers the
/// fields before it plus the stored payload.
pub(crate) mod v1 {
    use std::io::Read;

    use xxhash_rust::xxh3::Xxh3;

    use crate::{ChessBrowserError, Result};

    const FLAG_ZSTD: u8 = 1;
    const FIXED_PREFIX: usize = 4 + 1 + 2 + 2 + 4 + 4 + 8;

    fn corrupt(context: &str, what: &str) -> ChessBrowserError {
        ChessBrowserError::DatabaseCorrupt(format!("{context}: {what}"))
    }

    /// Reads and checks one record: `(fen, moves, record size)`, or `None`
    /// at a clean end of stream.
    pub(crate) fn read_record<R: Read>(
        data: &mut R,
        context: &str,
    ) -> Result<Option<(String, Vec<String>, u64)>> {
        let mut prefix = [0u8; FIXED_PREFIX];
        match data.read_exact(&mut prefix) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
            Err(e) => return Err(e.into()),
        }
        let flag = prefix[4];
        let fen_len = u16::from_le_bytes(prefix[5..7].try_into().unwrap()) as usize;
        let move_count = u16::from_le_bytes(prefix[7..9].try_into().unwrap()) as usize;
        let payload_len = u32::from_le_bytes(prefix[9..13].try_into().unwrap()) as usize;
        let stored_len = u32::from_le_bytes(prefix[13..17].try_into().unwrap()) as usize;
        let expected_crc = u64::from_le_bytes(prefix[17..25].try_into().unwrap());
        if flag & !FLAG_ZSTD != 0 {
            return Err(corrupt(context, &format!("unknown record flags {flag:#04x}")));
        }

        let mut stored = vec![0u8; stored_len];
        data.read_exact(&mut stored)?;
        let mut crc = Xxh3::new();
        crc.update(&prefix[..FIXED_PREFIX - 8]);
        crc.update(&stored);
        if crc.digest() != expected_crc {
            return Err(corrupt(context, "record checksum mismatch (data is corrupted)"));
        }

        let payload = if flag & FLAG_ZSTD != 0 {
            zstd::bulk::decompress(&stored, payload_len)
                .map_err(|e| corrupt(context, &format!("decompression failed: {e}")))?
        } else if stored_len != payload_len {
            return Err(corrupt(context, "uncompressed record has mismatched lengths"));
        } else {
            stored
        };
        if payload.len() < fen_len {
            return Err(corrupt(context, "record payload shorter than its FEN"));
        }

        let fen = String::from_utf8(payload[..fen_len].to_vec())?;
        let mut cursor = &payload[fen_len..];
        let mut moves = Vec::with_capacity(move_count);
        for _ in 0..move_count {
            let Some((&len, rest)) = cursor.split_first() else {
                return Err(corrupt(context, "truncated move table"));
            };
            let len = usize::from(len);
            if rest.len() < len {
                return Err(corrupt(context, "truncated move bytes"));
            }
            moves.push(String::from_utf8(rest[..len].to_vec())?);
            cursor = &rest[len..];
        }
        Ok(Some((fen, moves, (FIXED_PREFIX + stored_len) as u64)))
    }

    /// Encodes one record (test fixtures for v4 databases).
    #[cfg(test)]
    pub(crate) fn encode_record(id: u32, fen: &str, moves: &[&str], compress: bool) -> Vec<u8> {
        let mut payload = fen.as_bytes().to_vec();
        for m in moves {
            payload.push(m.len() as u8);
            payload.extend_from_slice(m.as_bytes());
        }
        let stored = if compress {
            zstd::bulk::compress(&payload, 3).unwrap()
        } else {
            payload.clone()
        };
        let mut buf = Vec::new();
        buf.extend_from_slice(&id.to_le_bytes());
        buf.push(u8::from(compress));
        buf.extend_from_slice(&(fen.len() as u16).to_le_bytes());
        buf.extend_from_slice(&(moves.len() as u16).to_le_bytes());
        buf.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        buf.extend_from_slice(&(stored.len() as u32).to_le_bytes());
        let mut crc = Xxh3::new();
        crc.update(&buf);
        crc.update(&stored);
        buf.extend_from_slice(&crc.digest().to_le_bytes());
        buf.extend_from_slice(&stored);
        buf
    }
}

// ---------------------------------------------------------------------------
// Stage 2: segment reheading
// ---------------------------------------------------------------------------

/// Header growth when moving a segment from the flat 8-byte header to the
/// 32-byte v4 header. Entry offsets in `.idx` payloads are absolute and
/// must be shifted by this delta.
const SEGMENT_HEADER_DELTA: u32 = (format::HEADER_SIZE - format::LEGACY_HEADER_SIZE) as u32;

/// Deletes the exact-position index contents and flags the index stale so
/// the next board search rebuilds it from the games pair. The v4 exact
/// payload switched to deduplicated delta-varint game-id groups (component
/// version 2) — derived data never justifies a byte-level migration, and
/// the manifest/manifest-less open path treats the empty directory as a
/// valid zero-segment index.
fn reset_exact_index(db_path: &Path) -> Result<()> {
    let dir = exact_dir(db_path);
    for path in segment_files(&dir)? {
        fs::remove_file(&path)?;
    }
    let _ = fs::remove_file(dir.join("manifest"));
    crate::Database::write_index_dirty_marker(
        db_path,
        crate::position_index::IndexKind::Exact,
    )
}

/// Swaps a legacy 8-byte segment header for the sealed 32-byte v4 header.
/// `.dat` payloads are copied verbatim; `.idx` entries have their absolute
/// data offsets shifted by [`SEGMENT_HEADER_DELTA`]. Returns true when the
/// file changed. Idempotent: current files are left untouched, stale temps
/// are removed first, so an interrupted rehead simply redoes itself.
fn rehead_segment(path: &Path) -> Result<bool> {
    let tmp = path.with_extension("mig.tmp");
    let _ = fs::remove_file(&tmp);

    let kind = segment_kind(path)?;
    let is_idx = path.extension().and_then(|e| e.to_str()) == Some("idx");
    let mut src = File::open(path)?;

    match format::peek_header(&mut src)? {
        format::RawHeader::Current(_) => return Ok(false),
        format::RawHeader::Legacy { version } => {
            if !(MIN_MIGRATABLE_VERSION..=format::LEGACY_MAX_VERSION).contains(&version) {
                return Err(ChessBrowserError::Other(format!(
                    "{} uses unsupported format v{version}",
                    path.display()
                )));
            }
            // peek_header may have read past the 8-byte legacy header;
            // restart the payload copy exactly after it.
            src.seek(SeekFrom::Start(format::LEGACY_HEADER_SIZE as u64))?;
        }
    }

    let mut hasher = Xxh3::new();
    let mut dst = BufWriter::new(File::create(&tmp)?);
    let mut header = format::Header::new(kind);
    header.flags |= format::flags::SEALED;
    dst.write_all(&header.encode())?;

    if is_idx {
        // Rewrite entries one at a time, bumping the data-offset field.
        let (entry_size, offset_at) = match kind {
            format::component::EXACT_INDEX => (16usize, 8usize),
            _ => (10usize, 2usize),
        };
        let mut entry = vec![0u8; entry_size];
        loop {
            match src.read_exact(&mut entry) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
                Err(e) => return Err(e.into()),
            }
            let old = u32::from_le_bytes(entry[offset_at..offset_at + 4].try_into().unwrap());
            let new = old + SEGMENT_HEADER_DELTA;
            entry[offset_at..offset_at + 4].copy_from_slice(&new.to_le_bytes());
            hasher.update(&entry);
            dst.write_all(&entry)?;
        }
    } else {
        let mut buf = [0u8; 64 * 1024];
        loop {
            let n = src.read(&mut buf)?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
            dst.write_all(&buf[..n])?;
        }
    }

    dst.flush()?;
    dst.get_ref().sync_all()?;
    drop(dst);

    // Patch the checksum into the reserved header copy on disk.
    let mut out = fs::OpenOptions::new().write(true).open(&tmp)?;
    out.seek(SeekFrom::Start(16))?;
    out.write_all(&hasher.digest().to_le_bytes())?;
    out.sync_all()?;
    drop(out);

    fs::rename(&tmp, path)?;
    Ok(true)
}

/// Which index a segment file belongs to, from its parent directory name.
fn segment_kind(path: &Path) -> Result<u16> {
    let parent = path
        .parent()
        .and_then(|p| p.file_name())
        .and_then(|n| n.to_str())
        .unwrap_or_default();
    match parent {
        "positions" => Ok(format::component::EXACT_INDEX),
        "mask" => Ok(format::component::MASK_INDEX),
        other => Err(ChessBrowserError::DatabaseCorrupt(format!(
            "segment lives in unexpected directory '{other}'"
        ))),
    }
}

/// Every `seg_*.dat` / `seg_*.idx` file directly inside `dir`, sorted.
fn segment_files(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(files),
        Err(e) => return Err(e.into()),
    };
    for entry in entries {
        let path = entry?.path();
        if !path.is_file() {
            continue;
        }
        let stem = path.file_stem().and_then(|s| s.to_str());
        let ext = path.extension().and_then(|s| s.to_str());
        if stem.is_some_and(|s| s.starts_with("seg_")) && matches!(ext, Some("dat") | Some("idx")) {
            files.push(path);
        }
    }
    files.sort();
    Ok(files)
}

fn games_dat(db_path: &Path) -> PathBuf {
    db_path.join("games.dat")
}

fn exact_dir(db_path: &Path) -> PathBuf {
    db_path.join("positions")
}

fn mask_dir(db_path: &Path) -> PathBuf {
    db_path.join("mask")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::temp_db;
    use std::io::Write as W;

    fn legacy_header(version: u16) -> Vec<u8> {
        let mut buf = Vec::new();
        buf.extend_from_slice(&format::MAGIC);
        buf.extend_from_slice(&version.to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes());
        buf
    }

    /// Appends one v3-era record (id | fen_len u16 | fen | count u16 | moves).
    fn legacy_record(buf: &mut Vec<u8>, id: u32, fen: &str, moves: &[&str]) {
        buf.extend_from_slice(&id.to_le_bytes());
        buf.extend_from_slice(&(fen.len() as u16).to_le_bytes());
        buf.extend_from_slice(fen.as_bytes());
        buf.extend_from_slice(&(moves.len() as u16).to_le_bytes());
        for m in moves {
            buf.push(m.len() as u8);
            buf.extend_from_slice(m.as_bytes());
        }
    }

    const STD_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
    const GAME1_MOVES: [&str; 2] = ["e2e4", "e7e5"];
    const GAME2_MOVES: [&str; 4] = ["d2d4", "d7d5", "c2c4", "e7e6"];

    fn mask_query_ids(index: &crate::position_index::PositionIndex, key: u64) -> Vec<CbdbGameId> {
        index
            .stream_ids(key)
            .unwrap()
            .map(|item| item.map(|(_, id)| CbdbGameId(id)))
            .collect::<crate::Result<Vec<_>>>()
            .unwrap()
    }

    /// A minimal v3 database fixture: a directory plus its metadata.
    struct V3Fixture {
        path: PathBuf,
    }

    /// Builds a complete v3 database by hand: legacy games pair plus one
    /// segment per index directory.
    fn v3_fixture() -> V3Fixture {
        let path = temp_db();
        fs::create_dir_all(path.join("positions")).unwrap();
        fs::create_dir_all(path.join("mask")).unwrap();

        // games.dat + bare games.idx
        let mut dat = legacy_header(3);
        let mut idx: Vec<u8> = Vec::new();
        let fens = [STD_FEN, STD_FEN];
        let all_moves: [&[&str]; 2] = [&GAME1_MOVES, &GAME2_MOVES];
        let mut offset = format::LEGACY_HEADER_SIZE as u64;
        for (i, moves) in all_moves.iter().enumerate() {
            let before = dat.len();
            legacy_record(&mut dat, i as u32, fens[i], moves);
            idx.extend_from_slice(&offset.to_le_bytes());
            idx.extend_from_slice(&((1000 + i) as u64).to_le_bytes());
            offset += (dat.len() - before) as u64;
        }
        fs::write(path.join("games.dat"), &dat).unwrap();
        fs::write(path.join("games.idx"), &idx).unwrap();
        fs::write(path.join("metadata.db"), []).unwrap();

        // Exact index segment: one key group with two postings.
        let exact_hash: u64 = 0xABCD_EF01_2345_6789;
        let postings: [(u32, u16); 2] = [(0, 1), (1, 3)];
        let mut seg_dat = legacy_header(3);
        for (game, ply) in postings {
            seg_dat.extend_from_slice(&game.to_le_bytes());
            seg_dat.extend_from_slice(&ply.to_le_bytes());
        }
        let mut seg_idx = legacy_header(3);
        seg_idx.extend_from_slice(&exact_hash.to_le_bytes());
        seg_idx.extend_from_slice(&(format::LEGACY_HEADER_SIZE as u32).to_le_bytes());
        seg_idx.extend_from_slice(&(postings.len() as u32).to_le_bytes());
        fs::write(path.join("positions/seg_00000.dat"), &seg_dat).unwrap();
        fs::write(path.join("positions/seg_00000.idx"), &seg_idx).unwrap();
        fs::write(
            path.join("positions/manifest"),
            "# segment manifest\nseg_00000\n",
        )
        .unwrap();

        // Mask segment: key 42 → game ids 0 and 1 as delta varints (0, 1).
        let mut mask_dat = legacy_header(3);
        mask_dat.push(0);
        mask_dat.push(1);
        let mut mask_idx = legacy_header(3);
        mask_idx.extend_from_slice(&42u16.to_le_bytes());
        mask_idx.extend_from_slice(&(format::LEGACY_HEADER_SIZE as u32).to_le_bytes());
        mask_idx.extend_from_slice(&2u32.to_le_bytes());
        fs::write(path.join("mask/seg_00000.dat"), &mask_dat).unwrap();
        fs::write(path.join("mask/seg_00000.idx"), &mask_idx).unwrap();
        fs::write(
            path.join("mask/manifest"),
            "# segment manifest\nseg_00000\n",
        )
        .unwrap();

        V3Fixture { path }
    }

    #[test]
    fn detect_version_reports_current_for_fresh_database() {
        use crate::Database;
        let db_path = temp_db();
        Database::open(db_path.clone()).unwrap().close().unwrap();
        assert_eq!(
            detect_format_version(&db_path).unwrap(),
            format::CURRENT_VERSION
        );
        let _ = fs::remove_dir_all(&db_path);
    }

    #[test]
    fn detect_reports_legacy_version_for_v3_fixture() {
        let fx = v3_fixture();
        assert_eq!(detect_format_version(&fx.path).unwrap(), 3);
        let _ = fs::remove_dir_all(&fx.path);
    }

    #[test]
    fn dry_run_reports_plan_without_modifying_anything() {
        let fx = v3_fixture();
        let plan = dry_run(&fx.path).unwrap();
        assert_eq!(plan.from_version, 3);
        assert!(plan.files_to_rewrite >= 6); // pair + both segments + idx
        assert_eq!(plan.game_records, 2);

        assert_eq!(detect_format_version(&fx.path).unwrap(), 3);
        let _ = fs::remove_dir_all(&fx.path);
    }

    #[test]
    fn migrate_rewraps_everything_and_preserves_data() {
        let fx = v3_fixture();

        let outcome = migrate(&fx.path).unwrap();
        let MigrationOutcome::Migrated(report) = outcome else {
            panic!("expected migration");
        };
        assert_eq!(report.from_version, 3);
        assert_eq!(report.game_records_rewritten, 2);

        assert_eq!(
            detect_format_version(&fx.path).unwrap(),
            format::CURRENT_VERSION
        );

        // Storage reads back exactly what went in.
        let storage = crate::storage::Storage::open_existing(&fx.path).unwrap();
        assert_eq!(storage.game_count().unwrap(), 2);
        let g1 = storage.read_game(CbdbGameId(0)).unwrap().unwrap();
        assert_eq!(g1.initial_fen, STD_FEN);
        assert_eq!(g1.game_hash, 1000);
        assert_eq!(
            g1.moves,
            GAME1_MOVES
                .iter()
                .map(|s| s.to_string())
                .collect::<Vec<_>>()
        );
        let g2 = storage.read_game(CbdbGameId(1)).unwrap().unwrap();
        assert_eq!(g2.game_hash, 1001);
        assert_eq!(g2.moves.len(), 4);
        drop(storage);

        // The exact index payload changed with v4: its legacy segments are
        // gone and the index is flagged for a lazy rebuild.
        assert!(fx.path.join("positions.dirty").is_file());
        let exact = crate::position_index::PositionIndex::open_existing(
            &fx.path,
            "positions",
            crate::position_index::IndexKind::Exact,
        )
        .unwrap();
        assert_eq!(exact.segment_count(), 0);
        drop(exact);

        // Mask index still answers its key.
        let mask = crate::position_index::PositionIndex::open_existing(
            &fx.path,
            "mask",
            crate::position_index::IndexKind::Mask,
        )
        .unwrap();
        assert_eq!(mask.segment_count(), 1);
        let ids = mask_query_ids(&mask, 42);
        assert_eq!(ids, vec![CbdbGameId(0), CbdbGameId(1)]);

        let _ = fs::remove_dir_all(&fx.path);
    }

    #[test]
    fn migration_is_idempotent_once_current() {
        let fx = v3_fixture();
        migrate(&fx.path).unwrap();
        match migrate(&fx.path).unwrap() {
            MigrationOutcome::AlreadyCurrent { version } => {
                assert_eq!(version, format::CURRENT_VERSION)
            }
            other => panic!("expected AlreadyCurrent, got {other:?}"),
        }
        let _ = fs::remove_dir_all(&fx.path);
    }

    #[test]
    fn migrate_completes_after_interruption_between_renames() {
        let fx = v3_fixture();

        // Simulate a crash after games.dat was swapped but before the new
        // index was renamed into place: current dat + legacy idx.
        let data_tmp = fx.path.join("games.mig.dat.tmp");
        let _ = fs::copy(fx.path.join("games.dat"), &data_tmp).unwrap();
        let mut no_progress = None;
        rewrite_games_pair(&fx.path, PairSource::Legacy, None, 0, &mut no_progress).unwrap();

        // Rerunning the full migration must detect and heal the state.
        let outcome = migrate(&fx.path).unwrap();
        assert!(matches!(outcome, MigrationOutcome::Migrated(_)));
        assert_eq!(
            detect_format_version(&fx.path).unwrap(),
            format::CURRENT_VERSION
        );

        let storage = crate::storage::Storage::open_existing(&fx.path).unwrap();
        assert_eq!(storage.game_count().unwrap(), 2);
        assert!(storage.has_game(1000).unwrap());
        assert!(storage.has_game(1001).unwrap());

        let _ = fs::remove_dir_all(&fx.path);
    }

    #[test]
    fn rehead_is_idempotent_and_seals_payloads() {
        let fx = v3_fixture();
        let seg = fx.path.join("mask/seg_00000.dat");

        assert!(rehead_segment(&seg).unwrap());
        assert!(!rehead_segment(&seg).unwrap()); // already current

        let mut file = File::open(&seg).unwrap();
        match format::peek_header(&mut file).unwrap() {
            format::RawHeader::Current(header) => {
                assert!(header.is_sealed());
                assert_eq!(header.component_id, format::component::MASK_INDEX);
                // Payload checksum must cover the original bytes.
                let payload_len = fs::metadata(&seg).unwrap().len() - format::HEADER_SIZE as u64;
                let mut hasher = Xxh3::new();
                let mut buf = vec![0u8; 1024];
                let mut remaining = payload_len;
                while remaining > 0 {
                    let n = file.read(&mut buf[..remaining.min(1024) as usize]).unwrap();
                    hasher.update(&buf[..n]);
                    remaining -= n as u64;
                }
                assert_eq!(header.payload_checksum, hasher.digest());
            }
            other => panic!("expected current header, got {other:?}"),
        }

        let _ = fs::remove_dir_all(&fx.path);
    }

    #[test]
    fn migrate_rejects_v2_with_actionable_error() {
        let fx = v3_fixture();
        set_games_dat_version(&fx.path, 2);
        let err = migrate(&fx.path).unwrap_err().to_string();
        assert!(err.contains("cannot handle") || err.contains("v2"), "{err}");
        let _ = fs::remove_dir_all(&fx.path);
    }

    #[test]
    fn migrate_rejects_newer_builds() {
        let fx = v3_fixture();
        migrate(&fx.path).unwrap();

        // Pretend a newer build bumped the component version.
        let mut header = {
            let mut f = File::open(games_dat(&fx.path)).unwrap();
            match format::peek_header(&mut f).unwrap() {
                format::RawHeader::Current(h) => h,
                _ => panic!(),
            }
        };
        header.component_version += 1;
        let bytes = header.encode();
        let mut f = fs::OpenOptions::new()
            .write(true)
            .open(games_dat(&fx.path))
            .unwrap();
        f.seek(SeekFrom::Start(0)).unwrap();
        f.write_all(&bytes).unwrap();
        f.sync_all().unwrap();

        assert_eq!(
            detect_format_version(&fx.path).unwrap(),
            format::CURRENT_VERSION + 1
        );
        let err = migrate(&fx.path).unwrap_err().to_string();
        assert!(err.contains("newer build"), "{err}");
        let _ = fs::remove_dir_all(&fx.path);
    }

    #[test]
    fn migrate_rejects_corrupt_header() {
        let fx = v3_fixture();
        let mut f = fs::OpenOptions::new()
            .write(true)
            .open(games_dat(&fx.path))
            .unwrap();
        f.seek(SeekFrom::Start(0)).unwrap();
        f.write_all(b"NOPE").unwrap();

        let err = migrate(&fx.path).unwrap_err();
        assert!(matches!(err, ChessBrowserError::InvalidFormat(_)));
        let _ = fs::remove_dir_all(&fx.path);
    }

    #[test]
    fn migrate_rejects_missing_database() {
        let err = migrate(Path::new("/nonexistent/cbdb"))
            .unwrap_err()
            .to_string();
        assert!(err.contains("does not exist"), "unexpected message: {err}");
    }

    /// Builds a v4 database: a current one whose games pair is rewritten
    /// in the v4 record format (component version 1), the first record
    /// compressed and the others raw, with a checkpoint over the v4 bytes.
    /// Returns
    /// the games as stored.
    fn v4_fixture() -> (PathBuf, Vec<crate::storage::StoredGame>) {
        let path = temp_db();
        {
            let mut db = crate::Database::open(path.clone()).unwrap();
            let pgn = path.join("in.pgn");
            let long: String = (1..=60)
                .map(|n| {
                    let (w, b) = if n % 2 == 1 { ("Nf3", "Nf6") } else { ("Ng1", "Ng8") };
                    format!("{n}. {w} {b} ")
                })
                .collect();
            fs::write(
                &pgn,
                format!(
                    "[White \"A\"]\n[Black \"B\"]\n[Result \"1-0\"]\n\n1. e4 e5 2. Nf3 Nc6 1-0\n\n\
                     [White \"C\"]\n[Black \"D\"]\n[Result \"*\"]\n[SetUp \"1\"]\n\
                     [FEN \"4k3/8/8/8/8/8/4P3/4K3 w - - 0 1\"]\n\n1. e4 Kd7 *\n\n\
                     [White \"E\"]\n[Black \"F\"]\n[Result \"1/2-1/2\"]\n\n{long}1/2-1/2\n"
                ),
            )
            .unwrap();
            assert_eq!(db.ingest_pgn(&pgn).unwrap().games_added, 3);
            db.close().unwrap();
        }
        let games = crate::storage::Storage::open_existing(&path)
            .unwrap()
            .read_all_games()
            .unwrap();

        let mut header = format::Header::new(format::component::STORAGE_DATA);
        header.component_version = 1;
        let mut dat = header.encode().to_vec();
        let mut header = format::Header::new(format::component::STORAGE_INDEX);
        header.component_version = 1;
        let mut idx = header.encode().to_vec();
        for (id, game) in games.iter().enumerate() {
            idx.extend_from_slice(&idx_entry(dat.len() as u64, game.game_hash));
            let moves: Vec<&str> = game.moves.iter().map(String::as_str).collect();
            dat.extend(v1::encode_record(id as u32, &game.initial_fen, &moves, id == 0));
        }
        fs::write(games_dat(&path), &dat).unwrap();
        fs::write(path.join("games.idx"), &idx).unwrap();
        crate::games_checkpoint::rebuild(&path);
        (path, games)
    }

    fn assert_games_match(path: &Path, expected: &[crate::storage::StoredGame]) {
        let games = crate::storage::Storage::open_existing(path)
            .unwrap()
            .read_all_games()
            .unwrap();
        assert_eq!(games.len(), expected.len());
        for (game, want) in games.iter().zip(expected) {
            assert_eq!(game.game_hash, want.game_hash);
            assert_eq!(game.initial_fen, want.initial_fen);
            assert_eq!(game.moves, want.moves);
        }
    }

    #[test]
    fn migrate_converts_v4_records_and_keeps_indexes() {
        let (path, games) = v4_fixture();
        assert_eq!(detect_format_version(&path).unwrap(), 4);
        let plan = dry_run(&path).unwrap();
        assert_eq!(plan.from_version, 4);
        assert_eq!(plan.game_records, 3);
        let v4_len = fs::metadata(games_dat(&path)).unwrap().len();
        assert!(crate::Database::open_existing(path.clone()).is_err());

        let MigrationOutcome::Migrated(report) = migrate(&path).unwrap() else {
            panic!("expected migration");
        };
        assert_eq!(report.from_version, 4);
        assert_eq!(report.game_records_rewritten, 3);
        assert_eq!(detect_format_version(&path).unwrap(), format::CURRENT_VERSION);
        assert!(fs::metadata(games_dat(&path)).unwrap().len() < v4_len);
        assert_games_match(&path, &games);

        // Ids are unchanged, so the indexes stay valid as they are.
        assert!(!path.join("positions.dirty").exists());
        assert!(crate::verify::verify(&path, true).unwrap().is_clean());
        let mut db = crate::Database::open_existing(path.clone()).unwrap();
        let ids = db
            .search_position_ids("4k3/8/8/8/4P3/8/8/4K3 b - - 0 1")
            .unwrap();
        assert_eq!(ids, vec![CbdbGameId(1)]);
        drop(db);

        assert!(matches!(
            migrate(&path).unwrap(),
            MigrationOutcome::AlreadyCurrent { .. }
        ));
        let _ = fs::remove_dir_all(&path);
    }

    /// A v4 migration that died between its renames (new games.dat, v4
    /// games.idx) is finished by the next run.
    #[test]
    fn migrate_heals_v4_interruption_between_renames() {
        let (path, games) = v4_fixture();
        let v4_idx = fs::read(path.join("games.idx")).unwrap();
        migrate(&path).unwrap();
        fs::write(path.join("games.idx"), &v4_idx).unwrap();
        assert!(dry_run(&path).unwrap().files_to_rewrite > 0);

        assert!(matches!(migrate(&path).unwrap(), MigrationOutcome::Migrated(_)));
        assert_eq!(detect_format_version(&path).unwrap(), format::CURRENT_VERSION);
        assert_games_match(&path, &games);
        assert!(crate::verify::verify(&path, true).unwrap().is_clean());
        let _ = fs::remove_dir_all(&path);
    }

    /// A corrupted v4 record stops the migration before anything is
    /// replaced.
    #[test]
    fn migrate_refuses_a_corrupt_v4_record() {
        let (path, _) = v4_fixture();
        let mut dat = fs::read(games_dat(&path)).unwrap();
        let last = dat.len() - 1;
        dat[last] ^= 0xFF;
        fs::write(games_dat(&path), &dat).unwrap();

        let err = migrate(&path).unwrap_err();
        assert!(matches!(err, ChessBrowserError::DatabaseCorrupt(_)), "{err}");
        assert_eq!(fs::read(games_dat(&path)).unwrap(), dat);
        assert_eq!(detect_format_version(&path).unwrap(), 4);
        let _ = fs::remove_dir_all(&path);
    }


    fn set_games_dat_version(db_path: &Path, version: u16) {
        let mut f = fs::OpenOptions::new()
            .write(true)
            .open(games_dat(db_path))
            .unwrap();
        f.seek(SeekFrom::Start(4)).unwrap();
        f.write_all(&version.to_le_bytes()).unwrap();
        f.sync_all().unwrap();
    }
}
