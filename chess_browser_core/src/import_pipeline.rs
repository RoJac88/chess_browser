//! Multi-file PGN import orchestration shared by every frontend.
//!
//! The per-file ingest itself lives in [`Database::ingest_pgn_with_progress_cancel`];
//! this module owns the loop *around* it: preloading the soft-deleted id set
//! once for dedup/restore, honoring cancellation between files as well as
//! inside them, turning per-file failures into report rows instead of
//! aborting the run, and the canonical progress weighting so all UIs show
//! the same percentages for the same work.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use crate::{Database, ImportPhase, ImportProgress, IngestOptions, IngestReport};

/// True when `cancel` is set. Shared definition of "cooperative cancel" for
/// every long-running operation.
pub fn is_cancelled(cancel: Option<&AtomicBool>) -> bool {
    cancel.is_some_and(|flag| flag.load(Ordering::Relaxed))
}

/// Canonical per-file progress weighting: parsing covers the first half of a
/// file's work, persisting the second half. Opening contributes nothing and
/// completion is always 100%.
pub fn phase_percent(phase: ImportPhase, completed: u64, total: Option<u64>) -> u64 {
    match phase {
        ImportPhase::Opening => 0,
        ImportPhase::Parsing | ImportPhase::Persisting => {
            let total = total.unwrap_or(1).max(1);
            let ratio = completed.min(total) as f64 / total as f64;
            match phase {
                ImportPhase::Parsing => (ratio * 50.0) as u64,
                ImportPhase::Persisting => 50 + (ratio * 50.0) as u64,
                _ => 0,
            }
        }
        ImportPhase::Completed => 100,
    }
}

/// Per-game unit accounting used by bulk transfer jobs (clipboard paste and
/// friends): parsing one game costs one unit, persisting one more, plus a
/// final flush unit per file.
pub fn transfer_units(phase: ImportPhase, completed: u64, file_games: u64) -> u64 {
    let file_total = file_games.saturating_mul(2).saturating_add(1);
    match phase {
        ImportPhase::Opening => 0,
        ImportPhase::Parsing => completed.min(file_games),
        ImportPhase::Persisting => file_games
            .saturating_add(completed.min(file_games.saturating_add(1)))
            .min(file_total),
        ImportPhase::Completed => file_total,
    }
}

/// One file's outcome inside a multi-file run: either an ingest report or a
/// row-level error (per-file failures never abort the whole run).
pub struct FileOutcome {
    pub path: PathBuf,
    pub report: Option<IngestReport>,
    pub error: Option<String>,
}

/// Result of [`MultiFileImport::run`]. `aborted` means cancellation was
/// observed between files; callers typically discard `files` in that case.
pub struct RunOutcome {
    pub files: Vec<FileOutcome>,
    pub aborted: bool,
}

/// Context handed to the progress callback for each ingested tick.
pub struct FileProgress<'a> {
    /// Zero-based position of this file within the run.
    pub index: usize,
    pub total_files: usize,
    pub progress: &'a ImportProgress,
    /// [`phase_percent`] for this tick.
    pub percent: u64,
}

/// Sequential importer over `paths` into one database.
pub struct MultiFileImport<'a> {
    pub db: &'a mut Database,
    pub paths: &'a [String],
    pub cancel: Option<&'a AtomicBool>,
    /// Tunables for every file of the run (`None` compression level = the
    /// database's stored per-database default).
    pub options: IngestOptions,
}

impl MultiFileImport<'_> {
    /// Runs every file in order. Cancellation between files stops the run
    /// (`RunOutcome::aborted`); a cancellation observed inside a file lets
    /// that file finish with whatever was already committed, then also marks
    /// the run aborted on the next boundary check.
    ///
    /// The whole run is one [`BulkImport`] session: the metadata import
    /// indexes are dropped once and recreated once (not per file or per
    /// batch), the tombstone snapshot is loaded once for every file of the
    /// run, and compaction runs once at the end — exactly where the old
    /// per-batch rebuilds and the caller's post-run compaction used to sit.
    /// Per-file failures keep the run going (reported as `FileOutcome`
    /// errors); a failed file leaves no attribution and no unpersisted
    /// window behind.
    pub fn run(
        self,
        mut on_progress: impl FnMut(&FileProgress<'_>) -> crate::Result<()>,
        mut on_file_done: impl FnMut(&FileOutcome) -> crate::Result<()>,
    ) -> crate::Result<RunOutcome> {
        let mut files = Vec::new();
        let total = self.paths.len();
        let mut session = self
            .db
            .begin_bulk_import_for(None, None, None, self.options)?;
        let mut aborted = false;
        for (index, pgn_path) in self.paths.iter().enumerate() {
            if is_cancelled(self.cancel) {
                aborted = true;
                break;
            }
            // The per-file closure borrows `on_progress`; the callback runs
            // sequentially on one thread.
            let mut per_file = |progress: ImportProgress| {
                let fp = FileProgress {
                    index,
                    total_files: total,
                    percent: phase_percent(progress.phase, progress.completed, progress.total),
                    progress: &progress,
                };
                on_progress(&fp)
            };
            let result =
                session.ingest_pgn_file(Path::new(pgn_path), self.cancel, &mut per_file);
            let outcome = match result {
                Ok(report) => FileOutcome {
                    path: PathBuf::from(pgn_path),
                    report: Some(report),
                    error: None,
                },
                Err(e) => FileOutcome {
                    path: PathBuf::from(pgn_path),
                    report: None,
                    error: Some(format!("Failed to import {}: {}", pgn_path, e)),
                },
            };
            // Hand the finished file to the caller before moving on, so any
            // per-file completion event stays interleaved with the run.
            on_file_done(&outcome)?;
            files.push(outcome);
        }
        if aborted {
            session.abort();
            return Ok(RunOutcome {
                files,
                aborted: true,
            });
        }
        // The window is empty at run boundaries (`end_file_scope` persists
        // every file's remainder under its own attribution); finish recreates
        // the metadata indexes once and compacts once for the whole run.
        session.finish(self.cancel, |_progress| Ok(()))?;
        Ok(RunOutcome {
            files,
            aborted: false,
        })
    }
}
