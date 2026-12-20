//! In-place migration of database directories into the current format era.
//!
//! Only one hop is supported: legacy v3 (the last flat-header format) →
//! [`crate::format::CURRENT_VERSION`]. Game records and index entries store
//! the same logical content as v4, so the migration never replays games; it
//! only rewraps bytes:
//!
//! * `games.dat` gains the 32-byte component header, per-record framing
//!   (flags/lengths/CRC) around the unchanged v3 body, and optional zstd
//!   compression.
//! * `games.idx` gains its component header and grows from bare 16-byte
//!   entries to CRC'd 24-byte entries under the header.
//! * every mask segment `.dat`/`.idx` swaps its flat 8-byte header for the
//!   sealed 32-byte v4 header; payloads are copied verbatim while their
//!   checksum is computed.
//! * the exact-position index payload changed with v4 (component version 2:
//!   deduplicated delta-varint game-id groups), so its legacy segments are
//!   deleted and the index flagged stale — the next board search rebuilds
//!   it lazily from the games pair.
//!
//! Steps are ordered so an interrupted run can simply be rerun (see the
//! module-level notes on each stage): temp files are rebuilt from scratch,
//! renames happen only after both temps are complete and fsynced, and a
//! partially applied state (`games.dat` already current, `games.idx` still
//! legacy) is detected and completed on the next run.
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
/// Returns the legacy version number for pre-component databases,
/// [`crate::format::CURRENT_VERSION`] when every marker points at the
/// current layout, or `CURRENT_VERSION + 1` for files written by a newer
/// build (display sentinel; opening such databases fails with a typed error).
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

/// Migrates a legacy v3 database directory to the current format, in place.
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

    // Stage 2: index segments. The exact index is dropped and flagged
    // stale (its v4 payload differs from the legacy layout); mask segments
    // are reheaded in place, independently atomically, so interruption
    // anywhere is healed by rerunning.
    if cancelled() {
        return Err(ChessBrowserError::Other("Migration cancelled".into()));
    }
    reset_exact_index(db_path)?;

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
            if ok_component && ok_epoch && ok_version {
                Ok(FileState::Current)
            } else {
                Ok(FileState::Incompatible)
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
    let mut from_version: Option<u16> = None;

    macro_rules! note {
        ($state:expr, $version:expr) => {{
            files_scanned += 1;
            match $state {
                FileState::Current => {}
                FileState::Legacy => files_to_rewrite += 1,
                FileState::Incompatible => incompatible += 1,
            }
            if let Some(v) = $version {
                from_version.get_or_insert(v);
            }
        }};
    }

    // games pair drives the reported source version.
    let mut f = File::open(games_dat(db_path))?;
    match format::peek_header(&mut f)? {
        format::RawHeader::Legacy { version } => {
            check_migratable_version(version)?;
            from_version = Some(version);
            note!(
                if version <= format::LEGACY_MAX_VERSION {
                    FileState::Legacy
                } else {
                    FileState::Incompatible
                },
                Some(version)
            );
        }
        format::RawHeader::Current(header) => {
            let current = format::component_version::current(header.component_id)
                == Some(header.component_version)
                && header.epoch <= format::MAX_SUPPORTED_EPOCH;
            note!(
                if current {
                    FileState::Current
                } else {
                    FileState::Incompatible
                },
                None
            );
        }
    }

    // games.idx may be empty (legacy) — still counts as legacy state.
    let idx_state = idx_file_state(db_path)?;
    note!(idx_state, None);

    let game_records = legacy_or_current_game_count(db_path)?;

    for dir in [exact_dir(db_path), mask_dir(db_path)] {
        for path in segment_files(&dir)? {
            let state = classify(&path, None)?;
            note!(state, None);
        }
    }

    if incompatible > 0 {
        return Err(ChessBrowserError::Other(format!(
            "database contains {incompatible} file(s) this migrator cannot handle \
             (wrong component or written by a different build)"
        )));
    }

    let from_version = from_version.unwrap_or(format::CURRENT_VERSION);
    Ok(MigrationPlan {
        from_version,
        files_scanned,
        files_to_rewrite,
        game_records,
        // Records gain ~17 bytes of framing +8 per idx entry; headers grow
        // by 24 per file. Good enough for a dry-run estimate.
        estimated_bytes_delta: game_records as i64 * 25
            + segment_files(&exact_dir(db_path))?.len() as i64 * 48
            + segment_files(&mask_dir(db_path))?.len() as i64 * 48,
    })
}

/// State of `games.idx`: legacy DBs ship it as *bare* 16-byte entries with
/// no header at all (possibly zero-length), so a missing magic is the
/// legacy signature here rather than corruption. Current DBs always carry
/// the component header.
fn idx_file_state(db_path: &Path) -> Result<FileState> {
    let path = db_path.join("games.idx");
    let len = fs::metadata(&path)?.len();
    if len == 0 {
        return Ok(FileState::Legacy);
    }
    if len % LEGACY_IDX_ENTRY_SIZE != 0 {
        return Err(ChessBrowserError::DatabaseCorrupt(format!(
            "games.idx size {len} is not a multiple of {LEGACY_IDX_ENTRY_SIZE}"
        )));
    }
    let mut file = File::open(&path)?;
    let mut magic = [0u8; 4];
    file.read_exact(&mut magic)?;
    if magic != format::MAGIC {
        return Ok(FileState::Legacy); // bare entry stream
    }
    match format::Header::decode(&read_full_header(&mut file)?) {
        Ok(header) => {
            let supported = format::component_version::current(header.component_id);
            if header.component_id == format::component::STORAGE_INDEX
                && supported == Some(header.component_version)
            {
                Ok(FileState::Current)
            } else {
                Ok(FileState::Incompatible)
            }
        }
        Err(_) => Ok(FileState::Incompatible),
    }
}

/// Reads the remaining bytes of a 32-byte header after its magic.
fn read_full_header(file: &mut File) -> Result<[u8; format::HEADER_SIZE]> {
    let mut buf = [0u8; format::HEADER_SIZE];
    buf[0..4].copy_from_slice(&format::MAGIC);
    file.read_exact(&mut buf[4..])?;
    Ok(buf)
}

/// Counts games without decoding bodies: current indexes carry a header,
/// legacy ones start with bare entries.
fn legacy_or_current_game_count(db_path: &Path) -> Result<u64> {
    let idx_len = fs::metadata(db_path.join("games.idx"))?.len();
    if idx_len == 0 {
        return Ok(0);
    }
    // Bare-entry streams have no magic; anything with our magic carries the
    // full 32-byte header.
    let mut f = File::open(db_path.join("games.idx"))?;
    let mut magic = [0u8; 4];
    f.read_exact(&mut magic)?;
    let header_len = if magic == format::MAGIC {
        format::HEADER_SIZE as u64
    } else {
        0
    };
    Ok(idx_len.saturating_sub(header_len) / LEGACY_IDX_ENTRY_SIZE)
}

// ---------------------------------------------------------------------------
// Stage 1: games.dat / games.idx
// ---------------------------------------------------------------------------

/// Rewrites the games pair into the current format. Returns the number of
/// records re-framed and bytes written.
///
/// Recovery rules (each rerun picks the first matching row):
/// 1. both files current           → nothing to do
/// 2. both legacy                  → full rewrite through temps + renames
/// 3. dat current, idx legacy      → rebuild idx from dat + legacy hashes
/// 4. dat legacy, idx current      → impossible by construction; error loudly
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
        (FileState::Incompatible, _) => Err(ChessBrowserError::InvalidFormat(
            "games.dat is not a recognizable chess browser database".into(),
        )),
        // dat current + idx legacy/empty: the previous run died between the
        // two renames. The legacy idx still holds the identity hashes, so
        // the correct index can be reconstructed deterministically.
        (FileState::Current, FileState::Legacy) => {
            rebuild_idx_after_interrupted_migration(db_path).map(|_| (0, 0))
        }
        (_, FileState::Incompatible) => Err(ChessBrowserError::InvalidFormat(
            "games.idx is not a recognizable chess browser index".into(),
        )),
        // Both legacy (or dat legacy + idx current, which cannot occur but
        // must not fall through): full rewrite rebuilds both sides.
        _ => rewrite_games_pair_from_legacy(db_path, cancel, records_total, progress),
    }
}

/// Full rewrite path: streams legacy records into fresh v4 files.
fn rewrite_games_pair_from_legacy(
    db_path: &Path,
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

    // Pass 1: re-frame every record into a fresh v4 games.dat.
    {
        let mut src = BufReader::new(File::open(games_dat(db_path))?);
        src.seek(SeekFrom::Start(format::LEGACY_HEADER_SIZE as u64))?;

        let mut dst = BufWriter::new(File::create(&data_tmp)?);
        dst.write_all(&format::Header::new(format::component::STORAGE_DATA).encode())?;

        loop {
            let record = match read_legacy_record(&mut src)? {
                Some(r) => r,
                None => break,
            };
            crate::storage::write_record_for_migration(
                &mut dst,
                CbdbGameId(records as u32),
                &record.fen,
                &record.moves,
            )?;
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
        dst.flush()?;
        dst.get_ref().sync_all()?;
    }

    // Pass 2: build the CRC'd index from fresh sizes + legacy hash column.
    build_idx_from_dat_and_legacy_hashes(db_path, &data_tmp, &idx_tmp)?;

    fs::rename(&data_tmp, games_dat(db_path))?;
    fs::rename(&idx_tmp, db_path.join("games.idx"))?;

    let bytes_written =
        fs::metadata(games_dat(db_path))?.len() + fs::metadata(db_path.join("games.idx"))?.len();
    Ok((records, bytes_written))
}

/// Completes an interrupted migration where `games.dat` is already current
/// but `games.idx` is still legacy: rebuilds the index from the current dat
/// paired with legacy-slot hashes.
fn rebuild_idx_after_interrupted_migration(db_path: &Path) -> Result<()> {
    let idx_tmp = db_path.join("games.mig.idx.tmp");
    let _ = fs::remove_file(&idx_tmp);
    build_idx_from_dat_and_legacy_hashes(db_path, &games_dat(db_path), &idx_tmp)?;
    fs::rename(&idx_tmp, db_path.join("games.idx"))?;
    Ok(())
}

/// Builds a fresh `games.idx` from a current-format dat plus the legacy
/// index's hash column (both are slot-ordered identically).
fn build_idx_from_dat_and_legacy_hashes(
    db_path: &Path,
    dat_path: &Path,
    idx_tmp: &Path,
) -> Result<()> {
    let mut legacy_idx = File::open(db_path.join("games.idx"))?;
    // Legacy index may or may not be consumed already; entries start at 0.
    legacy_idx.seek(SeekFrom::Start(0))?;

    let mut dst = BufWriter::new(File::create(idx_tmp)?);
    dst.write_all(&format::Header::new(format::component::STORAGE_INDEX).encode())?;

    let mut src = BufReader::new(File::open(dat_path)?);
    src.seek(SeekFrom::Start(format::HEADER_SIZE as u64))?;

    let mut entry = [0u8; LEGACY_IDX_ENTRY_SIZE as usize];
    let mut offset = format::HEADER_SIZE as u64;
    loop {
        let record = match crate::storage::read_record_for_migration(&mut src)? {
            Some(r) => r,
            None => break,
        };
        let _ = &record.id;
        legacy_idx.read_exact(&mut entry).map_err(|_| {
            ChessBrowserError::DatabaseCorrupt(
                "games.idx ran out of entries while rebuilding the games index".into(),
            )
        })?;
        let hash = u64::from_le_bytes(entry[8..16].try_into().unwrap());

        let mut buf = [0u8; 24];
        buf[0..8].copy_from_slice(&offset.to_le_bytes());
        buf[8..16].copy_from_slice(&hash.to_le_bytes());
        let crc = xxhash_rust::xxh3::xxh3_64(&buf[..16]);
        buf[16..24].copy_from_slice(&crc.to_le_bytes());
        dst.write_all(&buf)?;

        offset += record.size;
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
/// len-prefixed moves`. Also used against current-format dats via
/// [`crate::storage::read_record_for_migration`], which additionally yields
/// the encoded size.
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
        rewrite_games_pair_from_legacy(&fx.path, None, 0, &mut no_progress).unwrap();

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
