//! Maintenance and health reporting for a database directory.
//!
//! [`maintenance_report`] assembles everything an operator (or the GUI's
//! properties tab) needs to understand the current state of a v4 database
//! without opening it for writing:
//!
//! * the standard [`DatabaseStatus`] snapshot (which carries the
//!   attribution-ledger presence of every imported source file),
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

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::{DatabaseStatus, Result, format, index_maintenance, journal::Journal, verify};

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
    /// Stat of every registered source file (existence, size, modification
    /// since import). Empty in quick reports; statted in parallel in deep
    /// reports.
    pub sources: Vec<SourceStatInfo>,
}

/// Assembles the report. Read-only; safe while other processes browse.
pub fn maintenance_report(db_path: &Path) -> Result<MaintenanceReport> {
    build_report(db_path, true)
}

/// Like [`maintenance_report`] but skips everything that can block on slow
/// I/O so interactive callers (the GUI properties dialog) can render
/// instantly: the exact compression stats over `games.dat`, the structural
/// integrity pass over `games.idx` and the index segments, and statting the
/// registered source paths (`sources` stays empty and `exists` stays
/// `None`). Fetch the heavy checks with [`maintenance_deep_checks`]; the
/// per-file game presence is part of the snapshot already, computed from
/// the attribution ledger inside `metadata.db`.
pub fn maintenance_report_quick(db_path: &Path) -> Result<MaintenanceReport> {
    build_report(db_path, false)
}

/// The expensive checks skipped by [`maintenance_report_quick`], for
/// deferred/progressive rendering.
#[derive(Debug, Clone, Serialize)]
pub struct DeepChecks {
    pub compression: Option<CompressionStats>,
    pub integrity: QuickIntegrity,
    /// Stat of every registered source file (see [`SourceStatInfo`]).
    pub sources: Vec<SourceStatInfo>,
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
        sources: source_stat_infos(db_path)?,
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
    let sources = if deep {
        source_stat_infos(db_path)?
    } else {
        Vec::new()
    };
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
        sources,
    })
}

/// Deferred stat of one registered source file, reported by the deep
/// checks. Game presence is *not* part of this: it comes from the
/// attribution ledger in `metadata.db` and is included in every status
/// snapshot (`ImportedFileInfo::presence`).
#[derive(Debug, Clone, Serialize)]
pub struct SourceStatInfo {
    /// xxh3-64 of the source file's bytes at import time (registry key).
    pub file_hash: u64,
    /// Whether the path still exists on disk. Purely informational: game
    /// presence is known from the ledger even when the file is gone.
    pub exists: bool,
    /// Size of the source file on disk; `None` when it is missing.
    pub size_bytes: Option<u64>,
    /// The file on disk no longer matches the size/mtime recorded at import
    /// time, so reimporting it would see different content.
    pub modified_since_import: bool,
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

/// Stats every registered source file: existence, size and whether the file
/// changed on disk since its import was recorded. Stat-only — the source
/// files are never parsed.
fn source_stat_infos(db_path: &Path) -> Result<Vec<SourceStatInfo>> {
    let registry = crate::Database::load_file_registry(db_path)?;
    let mut entries: Vec<(u64, PathBuf)> = registry
        .files
        .into_iter()
        .map(|(hash, path)| (hash, path.unwrap_or_default()))
        .collect();
    entries.sort_unstable_by(|a, b| a.1.cmp(&b.1).then(a.0.cmp(&b.0)));

    // Several registry hashes can share one path (the file changed on disk
    // and was re-imported); stat each distinct path only once.
    let mut unique_paths: Vec<PathBuf> = entries.iter().map(|(_, path)| path.clone()).collect();
    unique_paths.sort();
    unique_paths.dedup();
    let stats = stat_source_paths(&unique_paths);

    Ok(entries
        .into_iter()
        .map(|(file_hash, path)| {
            let stat = stats.get(&path).copied().flatten();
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
            SourceStatInfo {
                file_hash,
                exists: stat.is_some(),
                size_bytes: stat.map(|stat| stat.size),
                modified_since_import,
            }
        })
        .collect())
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
