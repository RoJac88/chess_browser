//! In-place migration of database directories between CBDB format versions.
//!
//! Only one hop is supported: v2 → [`crate::format::CURRENT_VERSION`]. The v2
//! and current formats differ solely in the piece-square mask index — every
//! other component (`games.dat`, the exact-position index, metadata,
//! annotations, the ingested-file registry) is byte-for-byte identical, so a
//! migration deletes the obsolete mask segments, rewrites the 8-byte header of
//! each retained file in place, and flags the mask index dirty. The next
//! board search — or an explicit `reindex` command — rebuilds it from
//! `games.dat`.
//!
//! v1 databases cannot be migrated: their layout predates the current
//! storage code, so the only path forward is re-importing the source PGNs.

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

use crate::{ChessBrowserError, Database, Result, format, position_index::IndexKind};

/// Oldest format version this migrator can upgrade.
pub const MIN_MIGRATABLE_VERSION: u16 = 2;

/// What a migration (or dry run) found in the database directory.
#[derive(Debug, Clone)]
pub struct MigrationPlan {
    /// Format version of `games.dat`, i.e. the version being upgraded from.
    pub from_version: u16,
    /// Header-bearing files inspected (`games.dat` plus every exact-index
    /// and mask segment pair).
    pub files_scanned: usize,
    /// Retained files whose header still carries a non-current version.
    pub headers_to_rewrite: usize,
    /// Mask segment `.dat`/`.idx` files whose header is not at the current
    /// version — the stale data a migration deletes. Segments already at the
    /// current version (e.g. rebuilt after an earlier migration) are kept, so
    /// rerunning a completed migration changes nothing.
    pub mask_segments_removed: usize,
    /// Bytes reclaimed by deleting those stale mask segments.
    pub mask_bytes_freed: u64,
}

/// Result of [`migrate`].
#[derive(Debug, Clone)]
pub enum MigrationOutcome {
    /// Every retained file already carries the current version and no stale
    /// mask data was found; nothing was modified.
    AlreadyCurrent { version: u16 },
    /// The database was upgraded; see the embedded report for details.
    Migrated(Box<MigrationReport>),
}

/// What [`migrate`] actually did.
#[derive(Debug, Clone)]
pub struct MigrationReport {
    /// Format version the database was upgraded from.
    pub from_version: u16,
    pub files_scanned: usize,
    pub headers_rewritten: usize,
    pub mask_segments_removed: usize,
    pub mask_bytes_freed: u64,
}

/// Reads the format version stored in the database's `games.dat` header.
///
/// This is the authoritative version for the whole directory: every component
/// is written by the same build, so a single header identifies the database.
pub fn detect_format_version(db_path: &Path) -> Result<u16> {
    require_db_components(db_path)?;
    let games = games_dat(db_path);
    let mut file = File::open(&games)?;
    let (_, version) = read_cbdb_header(&mut file, &games)?;
    Ok(version)
}

/// Scans the database and reports what a migration would do, touching
/// nothing.
pub fn dry_run(db_path: &Path) -> Result<MigrationPlan> {
    require_db_components(db_path)?;
    let _lock = lock_db(db_path)?;
    scan(db_path).map(|(plan, _)| plan)
}

/// Migrates a v2 database directory to the current format, in place.
///
/// Steps, ordered so an interrupted run can simply be rerun: the stale mask
/// segments are deleted first (their content is superseded by a rebuild from
/// `games.dat`), then each retained header is rewritten to the current
/// version, then the mask index is flagged dirty. A crash mid-way leaves a
/// mixed state that both [`dry_run`] and a rerun of [`migrate`] accept and
/// complete.
///
/// The mask index is deliberately not rebuilt here; use
/// [`Database::reindex_dirty`] (CLI: `reindex`) to pay for that separately.
pub fn migrate(db_path: &Path) -> Result<MigrationOutcome> {
    require_db_components(db_path)?;
    let _lock = lock_db(db_path)?;
    let (plan, retained_files) = scan(db_path)?;

    let up_to_date = plan.headers_to_rewrite == 0 && plan.mask_segments_removed == 0;
    if up_to_date {
        return Ok(MigrationOutcome::AlreadyCurrent {
            version: plan.from_version,
        });
    }

    delete_mask_segments(db_path);

    let mut headers_rewritten = 0usize;
    for path in &retained_files {
        if bump_header_version(path, format::CURRENT_VERSION)? {
            headers_rewritten += 1;
        }
    }

    // The mask index was just invalidated; without this marker a subsequent
    // search would serve empty results instead of rebuilding first.
    Database::write_index_dirty_marker(db_path, IndexKind::Mask)?;

    Ok(MigrationOutcome::Migrated(Box::new(MigrationReport {
        from_version: plan.from_version,
        files_scanned: plan.files_scanned,
        headers_rewritten,
        mask_segments_removed: plan.mask_segments_removed,
        mask_bytes_freed: plan.mask_bytes_freed,
    })))
}

/// Validates required components, takes the shared advisory lock and scans
/// every header-bearing file. Returns the plan plus the retained files whose
/// headers may need rewriting.
fn scan(db_path: &Path) -> Result<(MigrationPlan, Vec<std::path::PathBuf>)> {
    require_db_components(db_path)?;

    let mut files_scanned = 0usize;
    let mut headers_to_rewrite = 0usize;
    let mut retained_files = Vec::new();
    let mut from_version: Option<u16> = None;

    let scan_retained = |path: &Path,
                         from_version: &mut Option<u16>,
                         files_scanned: &mut usize,
                         headers_to_rewrite: &mut usize,
                         retained: &mut Vec<std::path::PathBuf>|
     -> Result<()> {
        let mut file = File::open(path)?;
        let (magic_ok, version) = read_cbdb_header(&mut file, path)?;
        if !magic_ok {
            return Err(ChessBrowserError::InvalidFormat(format!(
                "{} is not a valid chess browser database file",
                path.display()
            )));
        }
        check_supported(version, path)?;
        *from_version = Some(from_version.unwrap_or(version));
        *files_scanned += 1;
        if version != format::CURRENT_VERSION {
            *headers_to_rewrite += 1;
        }
        retained.push(path.to_path_buf());
        Ok(())
    };

    scan_retained(
        &games_dat(db_path),
        &mut from_version,
        &mut files_scanned,
        &mut headers_to_rewrite,
        &mut retained_files,
    )?;

    for path in segment_files(&exact_dir(db_path))? {
        scan_retained(
            &path,
            &mut from_version,
            &mut files_scanned,
            &mut headers_to_rewrite,
            &mut retained_files,
        )?;
    }

    let mut mask_segments_removed = 0usize;
    let mut mask_bytes_freed = 0u64;
    for path in segment_files(&mask_dir(db_path))? {
        let size = fs::metadata(&path)?.len();
        let mut file = File::open(&path)?;
        let (magic_ok, version) = read_cbdb_header(&mut file, &path)?;
        if !magic_ok {
            return Err(ChessBrowserError::InvalidFormat(format!(
                "{} is not a valid chess browser database file",
                path.display()
            )));
        }
        check_supported(version, &path)?;
        files_scanned += 1;
        // Only stale mask data is migration evidence. Segments already at
        // the current version were rebuilt after an earlier migration (or
        // written by this build) and must survive so a rerun stays a no-op.
        if version != format::CURRENT_VERSION {
            mask_segments_removed += 1;
            mask_bytes_freed += size;
        }
    }

    Ok((
        MigrationPlan {
            from_version: from_version.unwrap_or(format::CURRENT_VERSION),
            files_scanned,
            headers_to_rewrite,
            mask_segments_removed,
            mask_bytes_freed,
        },
        retained_files,
    ))
}

/// Rejects anything this migrator does not handle, with actionable messages.
fn check_supported(version: u16, path: &Path) -> Result<()> {
    if version > format::CURRENT_VERSION {
        return Err(ChessBrowserError::Other(format!(
            "{} was written by a newer build (format v{version} > v{}); \
             upgrade chess_browser before migrating",
            path.display(),
            format::CURRENT_VERSION
        )));
    }
    if version < MIN_MIGRATABLE_VERSION {
        return Err(ChessBrowserError::Other(format!(
            "{} uses format v{version}; migrating v{} databases is not \
             supported — re-import the source PGN files into a new database",
            path.display(),
            version
        )));
    }
    Ok(())
}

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

/// Same advisory lock the lazy index rebuild takes, so a migration never runs
/// concurrently with a rebuild.
fn lock_db(db_path: &Path) -> Result<File> {
    use fs2::FileExt;
    let lock = OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .open(db_path.join("indexes.lock"))?;
    lock.lock_exclusive()?;
    Ok(lock)
}

/// Returns `(magic_matches, version)` from an 8-byte CBDB header.
fn read_cbdb_header(file: &mut File, path: &Path) -> Result<(bool, u16)> {
    let mut buf = [0u8; format::HEADER_SIZE];
    match file.read_exact(&mut buf) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
            return Err(ChessBrowserError::InvalidFormat(format!(
                "{} is too short to contain a database header",
                path.display()
            )));
        }
        Err(e) => return Err(e.into()),
    }
    let magic_ok = buf[0..4] == format::MAGIC;
    let version = u16::from_le_bytes(buf[4..6].try_into().unwrap());
    Ok((magic_ok, version))
}

/// Overwrites the version field of an in-place header. Returns true when the
/// file was modified.
fn bump_header_version(path: &Path, version: u16) -> Result<bool> {
    let mut file = OpenOptions::new().read(true).write(true).open(path)?;
    let (_, current) = read_cbdb_header(&mut file, path)?;
    if current == version {
        return Ok(false);
    }
    file.seek(SeekFrom::Start(4))?;
    file.write_all(&version.to_le_bytes())?;
    file.flush()?;
    file.sync_data()?;
    Ok(true)
}

/// Every `seg_*.dat` / `seg_*.idx` file directly inside `dir`.
fn segment_files(dir: &Path) -> Result<Vec<std::path::PathBuf>> {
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

/// Removes every mask index file (segments, manifest, temp leftovers),
/// keeping the directory itself. Missing directory is fine.
fn delete_mask_segments(db_path: &Path) {
    let dir = mask_dir(db_path);
    let entries = match fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(_) => return,
    };
    for entry in entries.filter_map(std::result::Result::ok) {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let name = path.file_name().and_then(|n| n.to_str());
        let removable = name.is_some_and(|name| {
            name.starts_with("seg_")
                || name == "manifest"
                || name.ends_with(".tmp")
                || name.ends_with(".dirty.tmp")
        });
        if removable {
            let _ = fs::remove_file(&path);
        }
    }
}

fn games_dat(db_path: &Path) -> std::path::PathBuf {
    db_path.join("games.dat")
}

fn exact_dir(db_path: &Path) -> std::path::PathBuf {
    db_path.join("positions")
}

fn mask_dir(db_path: &Path) -> std::path::PathBuf {
    db_path.join("mask")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    static TEST_COUNTER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

    fn temp_db() -> PathBuf {
        let dir = std::env::temp_dir().join("chess_browser_migration_test");
        std::fs::create_dir_all(&dir).unwrap();
        let n = TEST_COUNTER.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let path = dir.join(format!("db_{n}"));
        let _ = fs::remove_dir_all(&path);
        path
    }

    /// Builds a current-format database with one game, then rewinds every
    /// header to v2 — exactly what a real pre-migration twic-style database
    /// looks like to this code (identical retained bytes, old mask data).
    fn v2_fixture() -> PathBuf {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();

        let pgn_path = db_path.join("games.pgn");
        std::fs::write(
            &pgn_path,
            r#"[Event "A"]
[White "Alice"]
[Black "Bob"]
[Result "1-0"]

1. e4 e5 2. Nf3 Nc6 1-0
"#,
        )
        .unwrap();
        db.ingest_pgn(&pgn_path).unwrap();
        db.close().unwrap();

        set_all_headers(&db_path, 2);
        assert_eq!(detect_format_version(&db_path).unwrap(), 2);
        db_path
    }

    /// Rewrites the version field of every header-bearing file.
    fn set_all_headers(db_path: &Path, version: u16) {
        set_header(&games_dat(db_path), version);
        for path in segment_files(&exact_dir(db_path)).unwrap() {
            set_header(&path, version);
        }
        for path in segment_files(&mask_dir(db_path)).unwrap() {
            set_header(&path, version);
        }
    }

    fn set_header(path: &Path, version: u16) {
        let mut file = OpenOptions::new().write(true).open(path).unwrap();
        file.seek(SeekFrom::Start(4)).unwrap();
        file.write_all(&version.to_le_bytes()).unwrap();
        file.sync_all().unwrap();
    }

    #[test]
    fn detect_version_reports_current_for_fresh_database() {
        let db_path = temp_db();
        let db = Database::open(db_path.clone()).unwrap();
        db.close().unwrap();
        assert_eq!(
            detect_format_version(&db_path).unwrap(),
            format::CURRENT_VERSION
        );
        let _ = fs::remove_dir_all(&db_path);
    }

    #[test]
    fn dry_run_reports_plan_without_modifying_anything() {
        let db_path = v2_fixture();

        let before_headers: Vec<_> = segment_files(&exact_dir(&db_path))
            .unwrap()
            .iter()
            .map(|p| fs::metadata(p).unwrap().len())
            .collect();
        let mask_before = fs::read_dir(mask_dir(&db_path)).unwrap().count();

        let plan = dry_run(&db_path).unwrap();
        assert_eq!(plan.from_version, 2);
        assert!(plan.headers_to_rewrite > 0);
        assert!(plan.mask_segments_removed > 0);
        assert!(plan.mask_bytes_freed > 0);

        // Nothing changed.
        assert_eq!(detect_format_version(&db_path).unwrap(), 2);
        assert!(!Database::specific_dirty_marker_path(&db_path, IndexKind::Mask).exists());
        assert_eq!(
            fs::read_dir(mask_dir(&db_path)).unwrap().count(),
            mask_before
        );
        let after_headers: Vec<_> = segment_files(&exact_dir(&db_path))
            .unwrap()
            .iter()
            .map(|p| fs::metadata(p).unwrap().len())
            .collect();
        assert_eq!(before_headers, after_headers);

        let _ = fs::remove_dir_all(&db_path);
    }

    #[test]
    fn migrate_upgrades_retained_headers_and_flags_mask_dirty() {
        let db_path = v2_fixture();
        let exact_segments_before = segment_files(&exact_dir(&db_path)).unwrap().len();
        let mask_segments_before = segment_files(&mask_dir(&db_path)).unwrap().len();
        assert!(mask_segments_before > 0);

        let outcome = migrate(&db_path).unwrap();
        let MigrationOutcome::Migrated(report) = outcome else {
            panic!("expected a migration, got {outcome:?}");
        };
        assert_eq!(report.from_version, 2);
        assert_eq!(report.headers_rewritten, 1 + exact_segments_before);
        assert_eq!(report.mask_segments_removed, mask_segments_before);

        // All retained headers are now current.
        assert_eq!(
            detect_format_version(&db_path).unwrap(),
            format::CURRENT_VERSION
        );
        for path in segment_files(&exact_dir(&db_path)).unwrap() {
            let mut file = File::open(&path).unwrap();
            assert_eq!(
                read_cbdb_header(&mut file, &path).unwrap().1,
                format::CURRENT_VERSION
            );
        }

        // Mask segments are gone and the index is flagged stale.
        assert!(segment_files(&mask_dir(&db_path)).unwrap().is_empty());
        assert!(db_path.join("mask.dirty").is_file());

        // The database opens and its retained data is intact; the first mask
        // search pays the rebuild and finds the game again.
        let mut db = Database::open_existing(db_path.clone()).unwrap();
        let initial = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
        assert_eq!(db.search_by_position(initial).unwrap().len(), 1);
        assert_eq!(db.game_count().unwrap(), 1);
        drop(db);

        let _ = fs::remove_dir_all(&db_path);
    }

    #[test]
    fn migrate_is_idempotent_once_current() {
        let db_path = v2_fixture();
        migrate(&db_path).unwrap();

        match migrate(&db_path).unwrap() {
            MigrationOutcome::AlreadyCurrent { version } => {
                assert_eq!(version, format::CURRENT_VERSION)
            }
            other => panic!("expected AlreadyCurrent, got {other:?}"),
        }

        let _ = fs::remove_dir_all(&db_path);
    }

    #[test]
    fn migrate_does_not_discard_a_rebuilt_mask_index() {
        let db_path = v2_fixture();
        migrate(&db_path).unwrap();

        // Rebuild the mask lazily, as a board search would.
        let mut db = Database::open_existing(db_path.clone()).unwrap();
        let constraint = crate::MaskConstraint {
            piece: crate::PieceType::Pawn,
            color: crate::Color::White,
            square: crate::parse_square("e4").unwrap(),
        };
        let matches = db.search_by_mask(&[constraint]).unwrap();
        // The pawn lands on e4 at ply 1 and stays through ply 4.
        assert_eq!(matches.len(), 4);
        drop(db);

        // The rebuilt segments carry the current version; a rerun must leave
        // them (and their query results) alone.
        match migrate(&db_path).unwrap() {
            MigrationOutcome::AlreadyCurrent { .. } => {}
            other => panic!("expected AlreadyCurrent, got {other:?}"),
        }
        assert!(!segment_files(&mask_dir(&db_path)).unwrap().is_empty());

        let _ = fs::remove_dir_all(&db_path);
    }

    #[test]
    fn migrate_completes_after_interruption_leaving_mixed_versions() {
        let db_path = v2_fixture();
        // Simulate a crash after some headers were bumped but before the mask
        // segments were deleted.
        set_header(&games_dat(&db_path), format::CURRENT_VERSION);
        let outcome = migrate(&db_path).unwrap();
        assert!(matches!(outcome, MigrationOutcome::Migrated(_)));
        assert_eq!(
            detect_format_version(&db_path).unwrap(),
            format::CURRENT_VERSION
        );

        let _ = fs::remove_dir_all(&db_path);
    }

    #[test]
    fn migrate_rejects_v1_with_actionable_error() {
        let db_path = v2_fixture();
        set_header(&games_dat(&db_path), 1);

        let err = migrate(&db_path).unwrap_err().to_string();
        assert!(err.contains("v1"), "unexpected message: {err}");
        assert!(err.contains("re-import"), "unexpected message: {err}");

        let _ = fs::remove_dir_all(&db_path);
    }

    #[test]
    fn migrate_rejects_newer_version() {
        let db_path = v2_fixture();
        set_header(&games_dat(&db_path), format::CURRENT_VERSION + 1);

        let err = migrate(&db_path).unwrap_err().to_string();
        assert!(err.contains("newer build"), "unexpected message: {err}");

        let _ = fs::remove_dir_all(&db_path);
    }

    #[test]
    fn migrate_rejects_corrupt_header() {
        let db_path = v2_fixture();
        let mut file = OpenOptions::new()
            .write(true)
            .open(games_dat(&db_path))
            .unwrap();
        file.seek(SeekFrom::Start(0)).unwrap();
        file.write_all(b"NOPE").unwrap();

        let err = migrate(&db_path).unwrap_err();
        assert!(matches!(err, ChessBrowserError::InvalidFormat(_)));

        let _ = fs::remove_dir_all(&db_path);
    }

    #[test]
    fn migrate_rejects_missing_database() {
        let err = migrate(Path::new("/nonexistent/cbdb"))
            .unwrap_err()
            .to_string();
        assert!(err.contains("does not exist"), "unexpected message: {err}");
    }
}
