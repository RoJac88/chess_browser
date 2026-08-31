//! Maintenance and health reporting for a database directory.
//!
//! [`maintenance_report`] assembles everything an operator (or the GUI's
//! properties tab) needs to understand the current state of a v4 database
//! without opening it for writing:
//!
//! * the standard [`DatabaseStatus`] snapshot,
//! * a storage breakdown per component,
//! * exact compression statistics (from record framing headers only — no
//!   decompression),
//! * incremental-maintenance state (pending edit queue, tombstones),
//! * any pending cross-file journal transaction awaiting recovery,
//! * key-filter coverage per index,
//! * a quick structural integrity check.
//!
//! Everything is read-only; the one caveat is that the compression scan does
//! a sequential pass over `games.dat` record prefixes (25 bytes per game).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::{
    DatabaseStatus, Result, format, index_maintenance, journal::Journal, metadata_db::MetadataDb,
    pgn, storage, types::CbdbGameId, verify,
};

/// Exact per-record compression accounting derived from the framing headers.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct CompressionStats {
    /// Total game records found in `games.dat`.
    pub records: u64,
    /// Records stored with zstd payload compression.
    pub compressed_records: u64,
    /// Sum of on-disk payload bytes (`stored_len`), excluding framing.
    pub stored_bytes: u64,
    /// Sum of uncompressed payload bytes (`payload_len`).
    pub uncompressed_bytes: u64,
}

impl CompressionStats {
    /// Bytes saved by compression; zero when nothing is compressed. Exact,
    /// because the framing stores both lengths side by side.
    pub fn saved_bytes(&self) -> u64 {
        self.uncompressed_bytes.saturating_sub(self.stored_bytes)
    }

    /// Saved fraction of the uncompressed payload size, e.g. `0.72` means
    /// 72 % saved. Zero when there is no compressed data.
    pub fn ratio(&self) -> f64 {
        if self.uncompressed_bytes == 0 {
            0.0
        } else {
            self.saved_bytes() as f64 / self.uncompressed_bytes as f64
        }
    }
}

/// A cross-file transaction found unfinished in `ops.journal`.
#[derive(Debug, Clone, Serialize)]
pub struct PendingJournal {
    pub txn: u64,
    /// Operation kind: `ingest`, `edit`, or `purge`.
    pub op: String,
}

/// Key-filter coverage for one index directory.
#[derive(Debug, Clone, Serialize)]
pub struct FilterCoverage {
    /// Directory name: `positions` or `mask`.
    pub index: String,
    pub segments_with_filter: u64,
    pub total_segments: u64,
}

/// One row of the storage breakdown.
#[derive(Debug, Clone, Serialize)]
pub struct StorageEntry {
    pub name: String,
    pub size_bytes: u64,
}

/// Quick (structure-only) integrity result.
#[derive(Debug, Clone, Serialize)]
pub struct QuickIntegrity {
    pub ok: bool,
    /// `(file, problem)` pairs; empty when `ok`.
    pub problems: Vec<(String, String)>,
}

/// Full maintenance/health snapshot for a database directory.
#[derive(Debug, Clone, Serialize)]
pub struct MaintenanceReport {
    pub status: DatabaseStatus,
    /// Per-component sizes, largest role first: games pair, metadata, then
    /// each index directory.
    pub storage: Vec<StorageEntry>,
    pub compression: Option<CompressionStats>,
    /// Games queued for incremental re-indexing.
    pub pending_edits: u64,
    /// Tombstoned game ids awaiting physical pruning by compaction.
    pub tombstones: u64,
    pub journal: Option<PendingJournal>,
    pub filters: Vec<FilterCoverage>,
    pub integrity: QuickIntegrity,
}

/// Assembles the report. Read-only; safe while other processes browse.
pub fn maintenance_report(db_path: &Path) -> Result<MaintenanceReport> {
    build_report(db_path, true)
}

/// Like [`maintenance_report`] but skips everything that can block on slow
/// I/O so interactive callers (the GUI properties dialog) can render
/// instantly: the exact compression stats over `games.dat`, the structural
/// integrity pass over `games.idx` and the index segments, and statting the
/// registered source paths (`exists` stays `None`). Fetch the heavy checks
/// with [`maintenance_deep_checks`]; per-file presence comes from
/// [`analyze_imported_files_with`].
pub fn maintenance_report_quick(db_path: &Path) -> Result<MaintenanceReport> {
    build_report(db_path, false)
}

/// The two expensive checks skipped by [`maintenance_report_quick`], for
/// deferred/progressive rendering.
#[derive(Debug, Clone, Serialize)]
pub struct DeepChecks {
    pub compression: Option<CompressionStats>,
    pub integrity: QuickIntegrity,
}

/// Runs the heavy scans [`maintenance_report_quick`] leaves out. Read-only;
/// safe while other processes browse.
pub fn maintenance_deep_checks(db_path: &Path) -> Result<DeepChecks> {
    Ok(DeepChecks {
        compression: compression_stats(db_path)?,
        integrity: {
            let problems = verify::structural_problems(db_path);
            QuickIntegrity {
                ok: problems.is_empty(),
                problems,
            }
        },
    })
}

fn build_report(db_path: &Path, deep: bool) -> Result<MaintenanceReport> {
    let status = crate::Database::inspect_status_opts(db_path, deep)?;
    let storage = storage_breakdown(db_path);
    let pending_edits =
        index_maintenance::read_list(db_path, index_maintenance::DIRTY_IDS_FILE)?.len() as u64;
    let tombstones = index_maintenance::read_tombstones(db_path)?.len() as u64;
    let journal = Journal::active_txn(db_path)?.map(|entry| PendingJournal {
        txn: entry.txn,
        op: entry.op,
    });
    let filters = filter_coverage(db_path);
    let (compression, integrity) = if deep {
        let problems = verify::structural_problems(db_path);
        (
            compression_stats(db_path)?,
            QuickIntegrity {
                ok: problems.is_empty(),
                problems,
            },
        )
    } else {
        (
            None,
            QuickIntegrity {
                ok: true,
                problems: Vec::new(),
            },
        )
    };

    Ok(MaintenanceReport {
        status,
        storage,
        compression,
        pending_edits,
        tombstones,
        journal,
        filters,
        integrity,
    })
}

/// Presence of one registered source file's games in the database.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct SourcePresence {
    /// Unique game identities found in the source file.
    pub source_games: u64,
    /// Identities that still have at least one live (non-deleted) game.
    pub live: u64,
    /// Identities whose games are all soft-deleted; reimporting the source
    /// restores them instead of duplicating.
    pub restorable: u64,
    /// Identities with no games left (purged, or edited into a different
    /// game); reimporting the source adds them back as new games.
    pub missing: u64,
}

impl SourcePresence {
    /// True when every identity of the source still maps to a live game —
    /// the same predicate the import fast-path uses to reject reimports.
    pub fn is_complete(&self) -> bool {
        self.restorable == 0 && self.missing == 0
    }
}

/// Analysis of one ingested-files registry entry (see
/// [`analyze_imported_files`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ImportedFileAnalysis {
    /// xxh3-64 of the source file's bytes at import time (registry key).
    pub file_hash: u64,
    /// Path recorded at import time; empty when the registry entry has none.
    pub path: PathBuf,
    pub exists: bool,
    /// Size of the source file on disk; `None` when it is missing.
    pub size_bytes: Option<u64>,
    /// The file on disk no longer matches the size/mtime recorded at import
    /// time, so parsing it says nothing about the games that were originally
    /// ingested. Always false for v1 registry entries (no metadata recorded).
    pub modified_since_import: bool,
    /// `None` when the source file is missing or could not be parsed.
    pub presence: Option<SourcePresence>,
}

/// Size/mtime of a stat'd regular file.
#[derive(Debug, Clone, Copy)]
struct SourceStat {
    size: u64,
    mtime: Option<i64>,
}

/// Stats every path in parallel with a small worker pool: one blocked stat
/// (e.g. a dead automount taking tens of seconds) then costs its wall time
/// once instead of once per path. Paths that are not regular files map to
/// `None`.
fn stat_source_paths(paths: &[PathBuf]) -> HashMap<PathBuf, Option<SourceStat>> {
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::thread;

    const MAX_THREADS: usize = 16;
    let next = AtomicUsize::new(0);
    let results = Mutex::new(HashMap::with_capacity(paths.len()));
    thread::scope(|scope| {
        for _ in 0..paths.len().min(MAX_THREADS) {
            scope.spawn(|| loop {
                let index = next.fetch_add(1, Ordering::SeqCst);
                if index >= paths.len() {
                    break;
                }
                let path = &paths[index];
                let stat = crate::Database::stat_source(path).map(|meta| SourceStat {
                    size: meta.size,
                    mtime: meta.mtime,
                });
                results.lock().unwrap().insert(path.clone(), stat);
            });
        }
    });
    results.into_inner().unwrap()
}

/// Classifies every registered source file's games as live / restorable /
/// missing, without opening the database (no locks), so it is safe to run
/// while the database is being browsed elsewhere. The dominant cost is
/// re-parsing each existing source file (hashes only), proportional to the
/// file size — the same work the import fast-path performs.
pub fn analyze_imported_files(db_path: &Path) -> Result<Vec<ImportedFileAnalysis>> {
    let mut analyses = Vec::new();
    analyze_imported_files_with(db_path, &mut |analysis| analyses.push(analysis))?;
    Ok(analyses)
}

/// Like [`analyze_imported_files`] but hands each entry's result to
/// `on_result` as soon as its source file has been parsed, so interactive
/// callers can resolve per-file status one by one. The shared inputs
/// (`games.idx` hashes, deleted ids) are computed once up front and the
/// source paths are stat'd concurrently.
pub fn analyze_imported_files_with(
    db_path: &Path,
    on_result: &mut dyn FnMut(ImportedFileAnalysis),
) -> Result<()> {
    let registry = crate::Database::load_file_registry(db_path)?;
    let hash_to_ids = stored_hash_ids(db_path)?;
    let deleted: HashSet<u32> = if db_path.join("metadata.db").is_file() {
        MetadataDb::open_existing(db_path)?.deleted_ids()?
    } else {
        HashSet::new()
    };

    let mut entries: Vec<(u64, PathBuf)> = registry
        .files
        .into_iter()
        .map(|(hash, path)| (hash, path.unwrap_or_default()))
        .collect();
    entries.sort_unstable_by(|a, b| a.1.cmp(&b.1).then(a.0.cmp(&b.0)));

    // Several registry hashes can share one path (the file changed on disk
    // and was re-imported); stat and parse each distinct path only once.
    let mut unique_paths: Vec<PathBuf> = entries.iter().map(|(_, path)| path.clone()).collect();
    unique_paths.sort();
    unique_paths.dedup();
    let stats = stat_source_paths(&unique_paths);

    let mut parsed: HashMap<PathBuf, Option<HashSet<u64>>> = HashMap::new();
    for (file_hash, path) in entries {
        let stat = stats.get(&path).copied().flatten();
        let exists = stat.is_some();
        let size_bytes = stat.map(|stat| stat.size);
        let modified_since_import = match (stat, registry.meta.get(&file_hash)) {
            (Some(stat), Some(imported)) => {
                stat.size != imported.size
                    || match (stat.mtime, imported.mtime) {
                        (Some(current), Some(recorded)) => current != recorded,
                        _ => false,
                    }
            }
            _ => false,
        };
        let source_hashes = if !exists {
            None
        } else {
            parsed
                .entry(path.clone())
                .or_insert_with(|| {
                    std::fs::File::open(&path)
                        .map_err(|_| ())
                        .and_then(|file| pgn::collect_hashes_only_reader(file).map_err(|_| ()))
                        .ok()
                })
                .clone()
        };
        let presence = source_hashes
            .as_ref()
            .map(|hashes| classify_presence(hashes, &hash_to_ids, &deleted));
        on_result(ImportedFileAnalysis {
            file_hash,
            path,
            exists,
            size_bytes,
            modified_since_import,
            presence,
        });
    }
    Ok(())
}

/// Classifies each source identity against the stored hash → ids map and the
/// deleted-id set, mirroring `Database::source_is_complete` exactly.
fn classify_presence(
    hashes: &HashSet<u64>,
    hash_to_ids: &HashMap<u64, Vec<CbdbGameId>>,
    deleted: &HashSet<u32>,
) -> SourcePresence {
    let mut presence = SourcePresence {
        source_games: hashes.len() as u64,
        live: 0,
        restorable: 0,
        missing: 0,
    };
    for hash in hashes {
        match hash_to_ids.get(hash) {
            None => presence.missing += 1,
            Some(ids) => {
                if ids.iter().any(|id| !deleted.contains(&id.0)) {
                    presence.live += 1;
                } else {
                    presence.restorable += 1;
                }
            }
        }
    }
    presence
}

/// Reads the identity hash → ids map from `games.idx` without opening the
/// database. Returns an empty map when the index is absent or not in the
/// current format (legacy databases carry no ingested-files registry either).
fn stored_hash_ids(db_path: &Path) -> Result<HashMap<u64, Vec<CbdbGameId>>> {
    let idx_path = db_path.join("games.idx");
    if !idx_path.is_file() {
        return Ok(HashMap::new());
    }
    let mut file = std::fs::File::open(&idx_path)?;
    match format::peek_header(&mut file)? {
        format::RawHeader::Current(header)
            if header.component_id == format::component::STORAGE_INDEX =>
        {
            header.ensure_current()?;
        }
        _ => return Ok(HashMap::new()),
    }
    storage::read_hash_ids_from_path(&idx_path)
}

/// Sizes for the fixed components plus the two index directories.
fn storage_breakdown(db_path: &Path) -> Vec<StorageEntry> {
    let mut entries = Vec::new();
    let mut push_file = |name: &str| {
        let path = db_path.join(name);
        if let Ok(meta) = std::fs::metadata(&path) {
            entries.push(StorageEntry {
                name: name.to_string(),
                size_bytes: meta.len(),
            });
        }
    };
    push_file("games.dat");
    push_file("games.idx");
    // Fold SQLite sidecar files into their database line so users see one
    // number for "metadata".
    let mut meta_size = file_size(db_path, "metadata.db");
    meta_size += file_size(db_path, "metadata.db-wal");
    meta_size += file_size(db_path, "metadata.db-shm");
    if meta_size > 0 {
        entries.push(StorageEntry {
            name: "metadata.db".to_string(),
            size_bytes: meta_size,
        });
    }
    for dir in ["positions", "mask"] {
        let path = db_path.join(dir);
        if path.is_dir() {
            entries.push(StorageEntry {
                name: dir.to_string(),
                size_bytes: crate::storage::dir_size(&path),
            });
        }
    }
    entries
}

fn file_size(db_path: &Path, name: &str) -> u64 {
    std::fs::metadata(db_path.join(name))
        .map(|m| m.len())
        .unwrap_or(0)
}

/// Walks `games.dat` record prefixes to compute exact compression stats.
/// Returns `None` for legacy (pre-v4) databases whose records lack the
/// framing fields.
fn compression_stats(db_path: &Path) -> Result<Option<CompressionStats>> {
    use std::io::{BufReader, Read, Seek, SeekFrom};

    const FIXED_PREFIX: usize = 25; // must match storage::record::FIXED_PREFIX

    let dat_path = db_path.join("games.dat");
    if !dat_path.is_file() {
        return Ok(None);
    }
    let mut file = BufReader::new(std::fs::File::open(&dat_path)?);
    match format::peek_header(&mut file)? {
        crate::format::RawHeader::Current(header)
            if header.component_id == format::component::STORAGE_DATA =>
        {
            header.ensure_current()?;
        }
        _ => return Ok(None),
    }
    file.seek(SeekFrom::Start(format::HEADER_SIZE as u64))?;

    let mut stats = CompressionStats::default();
    loop {
        let mut prefix = [0u8; FIXED_PREFIX];
        match file.read_exact(&mut prefix) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(e) => return Err(e.into()),
        }
        // Layout mirrors storage.rs: id u32 | flags u8 | fen_len u16 |
        // move_count u16 | payload_len u32 | stored_len u32 | crc u64.
        let flag = prefix[4];
        let payload_len = u32::from_le_bytes(prefix[9..13].try_into().unwrap()) as u64;
        let stored_len = u32::from_le_bytes(prefix[13..17].try_into().unwrap()) as u64;
        stats.records += 1;
        if flag & crate::storage::record_flag_zstd() != 0 {
            stats.compressed_records += 1;
        }
        stats.uncompressed_bytes += payload_len;
        stats.stored_bytes += stored_len;

        // Skip the stored payload without reading it into memory.
        use std::io::Seek;
        file.seek(SeekFrom::Current(stored_len as i64))?;
    }
    Ok(Some(stats))
}

/// Counts segments and filter sidecars per index directory from the files on
/// disk (manifest-agnostic, so it also works on databases that fail to open).
fn filter_coverage(db_path: &Path) -> Vec<FilterCoverage> {
    let mut out = Vec::new();
    for (dir_name, label) in [("positions", "positions"), ("mask", "mask")] {
        let dir = db_path.join(dir_name);
        if !dir.is_dir() {
            continue;
        }
        let mut total = 0u64;
        let mut filtered = 0u64;
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for entry in entries.filter_map(std::result::Result::ok) {
                let name = entry.file_name();
                let name = name.to_string_lossy();
                if name.starts_with("seg_") && name.ends_with(".dat") {
                    total += 1;
                    let flt = dir.join(format!("{}.flt", name.trim_end_matches(".dat")));
                    if flt.exists() {
                        filtered += 1;
                    }
                }
            }
        }
        out.push(FilterCoverage {
            index: label.to_string(),
            segments_with_filter: filtered,
            total_segments: total,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn build_db(moves_per_game: usize, games: usize) -> PathBuf {
        static COUNTER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let dir = std::env::temp_dir().join("chess_browser_maint_test");
        std::fs::create_dir_all(&dir).unwrap();
        let n = COUNTER.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let db_path = dir.join(format!("db_{n}"));
        let _ = std::fs::remove_dir_all(&db_path);

        let mut db = crate::Database::open(db_path.clone()).unwrap();
        let pgn = db_path.join("in.pgn");
        // A knight out-and-back cycle stays legal forever and its repeated
        // SAN strings compress well.
        const CYCLE: [&str; 4] = ["Nf3", "Nf6", "Ng1", "Ng8"];
        let body: String = CYCLE
            .chunks(2)
            .cycle()
            .take(moves_per_game.div_ceil(2))
            .enumerate()
            .map(|(i, pair)| format!("{}. {} {} ", i + 1, pair[0], pair[1]))
            .collect();
        let mut all = String::new();
        for i in 0..games {
            all.push_str(&format!(
                "[Event \"T\"]\n[White \"P{i}\"]\n[Black \"Q{i}\"]\n[Result \"*\"]\n\n{body}*\n"
            ));
        }
        std::fs::write(&pgn, all).unwrap();
        let _report = db.ingest_pgn(&pgn).unwrap();
        db.close().unwrap();
        db_path
    }

    #[test]
    fn fresh_v4_database_reports_complete_snapshot() {
        let db_path = build_db(200, 2); // long mainlines force compression
        let report = maintenance_report(&db_path).unwrap();

        assert_eq!(report.status.game_count, 2);
        assert!(report.status.format_is_current());
        assert_eq!(report.status.components.len(), 4);

        // Storage covers every major component.
        let names: Vec<_> = report.storage.iter().map(|s| s.name.as_str()).collect();
        for expected in ["games.dat", "games.idx", "metadata.db", "positions", "mask"] {
            assert!(names.contains(&expected), "missing {expected} in {names:?}");
        }

        // Long repetitive games compress; stats are exact.
        let stats = report.compression.expect("compression stats");
        assert_eq!(stats.records, 2);
        assert_eq!(stats.compressed_records, 2);
        assert!(stats.saved_bytes() > 0);
        assert!(stats.ratio() > 0.3, "ratio {}", stats.ratio());

        // Nothing pending, nothing broken.
        assert_eq!(report.pending_edits, 0);
        assert_eq!(report.tombstones, 0);
        assert!(report.journal.is_none());
        assert!(report.integrity.ok, "{:?}", report.integrity.problems);

        // Both segments carry filters after import.
        for coverage in &report.filters {
            assert_eq!(coverage.segments_with_filter, coverage.total_segments);
            assert!(coverage.total_segments >= 1);
        }

        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn quick_report_skips_heavy_checks_and_deep_checks_fill_them_in() {
        let db_path = build_db(200, 2);

        let quick = maintenance_report_quick(&db_path).unwrap();
        assert!(quick.compression.is_none());
        assert!(quick.integrity.ok);
        assert!(quick.integrity.problems.is_empty());
        // The stat/metadata side of the snapshot is complete.
        assert_eq!(quick.status.game_count, 2);
        assert_eq!(quick.pending_edits, 0);
        assert_eq!(quick.tombstones, 0);
        assert_eq!(quick.storage.len(), 5);

        let deep = maintenance_deep_checks(&db_path).unwrap();
        let compression = deep.compression.expect("compression stats");
        assert_eq!(compression.records, 2);
        assert!(compression.compressed_records > 0);
        assert!(deep.integrity.ok, "{:?}", deep.integrity.problems);

        // The full report agrees with quick + deep.
        let full = maintenance_report(&db_path).unwrap();
        assert_eq!(full.compression, deep.compression);
        assert_eq!(full.integrity.problems, deep.integrity.problems);

        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn analyze_streams_one_result_per_registry_entry() {
        let db_path = build_db(4, 2);
        // build_db imports in.pgn (2 games), so the registry has one entry.
        let mut streamed = Vec::new();
        analyze_imported_files_with(&db_path, &mut |analysis| {
            streamed.push(analysis);
        })
        .unwrap();
        assert_eq!(streamed.len(), 1);
        assert_eq!(streamed[0].path, db_path.join("in.pgn"));
        assert_eq!(streamed[0].presence.unwrap().source_games, 2);

        // The collecting API matches the streaming one.
        assert_eq!(analyze_imported_files(&db_path).unwrap(), streamed);

        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn edited_game_shows_up_in_pending_and_tombstones() {
        let db_path = build_db(4, 1);
        {
            let mut db = crate::Database::open_writer(db_path.clone()).unwrap();
            let tags = db.get_game(crate::CbdbGameId(0)).unwrap().unwrap().tags;
            let edited = crate::AnnotatedGame {
                initial_comment: None,
                initial_tags: Vec::new(),
                moves: vec![crate::AnnotatedMove {
                    san: "c4".into(),
                    uci: "c2c4".into(),
                    nags: vec![],
                    comment: None,
                    tags: vec![],
                    variations: vec![],
                }],
            };
            db.save_game(crate::CbdbGameId(0), &tags, &[], &edited)
                .unwrap();
        }

        let report = maintenance_report(&db_path).unwrap();
        assert_eq!(report.pending_edits, 1);
        assert_eq!(report.tombstones, 1);

        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn legacy_database_reports_no_compression_and_integrity_problem() {
        // Hand-build a minimal v3-style directory.
        let dir = std::env::temp_dir().join(format!("maint_legacy_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut legacy = Vec::new();
        legacy.extend_from_slice(b"CBDB");
        legacy.extend_from_slice(&3u16.to_le_bytes());
        legacy.extend_from_slice(&0u16.to_le_bytes());
        std::fs::write(dir.join("games.dat"), &legacy).unwrap();
        std::fs::write(dir.join("games.idx"), []).unwrap();
        std::fs::write(dir.join("metadata.db"), []).unwrap();

        let report = maintenance_report(&dir).unwrap();
        assert!(report.compression.is_none());
        assert!(!report.integrity.ok);
        assert!(
            report
                .integrity
                .problems
                .iter()
                .any(|(_, msg)| msg.contains("migrate"))
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
