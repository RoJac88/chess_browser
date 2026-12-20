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

use std::path::Path;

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
}

/// Assembles the report. Read-only; safe while other processes browse.
pub fn maintenance_report(db_path: &Path) -> Result<MaintenanceReport> {
    build_report(db_path, true)
}

/// Like [`maintenance_report`] but skips everything that can block on slow
/// I/O so interactive callers (the GUI properties dialog) can render
/// instantly: the exact compression stats over `games.dat` and the
/// structural integrity pass over `games.idx` and the index segments. Fetch
/// the heavy checks with [`maintenance_deep_checks`]; the per-file game
/// presence is part of the snapshot already, computed from the attribution
/// ledger inside `metadata.db`. Registered source paths are never stat'd.
pub fn maintenance_report_quick(db_path: &Path) -> Result<MaintenanceReport> {
    build_report(db_path, false)
}

/// The expensive checks skipped by [`maintenance_report_quick`], for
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
    let status = crate::Database::inspect_status(db_path)?;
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
    push_file(crate::facts::FILE_NAME);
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
/// framing fields, and for files a newer build wrote (their framing is not
/// ours to guess at).
fn compression_stats(db_path: &Path) -> Result<Option<CompressionStats>> {
    use std::io::{BufReader, Read, Seek, SeekFrom};

    const FIXED_PREFIX: usize = 25; // must match storage::record::FIXED_PREFIX

    let dat_path = db_path.join("games.dat");
    if !dat_path.is_file() {
        return Ok(None);
    }
    let mut file = BufReader::new(std::fs::File::open(&dat_path)?);
    match format::peek_header(&mut file) {
        Ok(crate::format::RawHeader::Current(header))
            if header.component_id == format::component::STORAGE_DATA =>
        {
            match header.ensure_current() {
                Ok(()) => {}
                Err(crate::ChessBrowserError::IncompatibleVersion { .. }) => return Ok(None),
                Err(e) => return Err(e),
            }
        }
        Ok(_) | Err(crate::ChessBrowserError::IncompatibleVersion { .. }) => return Ok(None),
        Err(e) => return Err(e),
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
/// Only the mask index uses filters: exact segments answer misses from
/// their own bucket directory.
fn filter_coverage(db_path: &Path) -> Vec<FilterCoverage> {
    let mut out = Vec::new();
    for (dir_name, label) in [("mask", "mask")] {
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

        // The mask segment carries its filter after import.
        assert_eq!(report.filters.len(), 1);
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
