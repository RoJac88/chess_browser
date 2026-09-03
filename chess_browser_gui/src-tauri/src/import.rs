//! Tauri-side adapter over [`chess_browser_core::import_pipeline`]: maps
//! core progress/reports onto the IPC DTOs. The multi-file loop, cancellation
//! policy, and progress weighting live in core so every frontend behaves
//! identically.

use std::path::Path;
use std::sync::atomic::AtomicBool;

use chess_browser_core::{
    import_pipeline::{is_cancelled, MultiFileImport},
    Database, ImportProgress,
};

use crate::dto::{IngestReportDto, ImportProgressDto};
use crate::tasks::TASK_CANCELLED;

/// Imports `pgn_paths` into the database at `db_path`, reporting per-file
/// progress and honoring `cancel` between files *and* inside each file's
/// parse/persist loop.
///
/// Cancellation aborts the entire run: partial reports are discarded and
/// [`TASK_CANCELLED`] is returned so callers can distinguish an aborted run
/// from per-file failures (which are reported as rows instead).
pub fn run_import(
    db_path: String,
    pgn_paths: Vec<String>,
    cancel: Option<&AtomicBool>,
    on_progress: impl FnMut(ImportProgressDto) -> Result<(), String>,
) -> Result<Vec<IngestReportDto>, String> {
    if is_cancelled(cancel) {
        return Err(TASK_CANCELLED.to_string());
    }
    let path = Path::new(&db_path).to_path_buf();
    let mut db =
        Database::open_writer(path).map_err(|e| format!("Failed to open database: {}", e))?;
    let operation_total = pgn_paths.len() as u64;
    let total_files = pgn_paths.len();

    let mut reports = Vec::new();
    // Both callbacks emit through the same channel; `run` invokes them
    // sequentially on one thread, so a `RefCell` suffices.
    let sink = std::cell::RefCell::new(on_progress);
    let outcome = MultiFileImport {
        db: &mut db,
        paths: &pgn_paths,
        cancel,
        // Imports use the database's stored per-database compression
        // default (the GUI has no per-import override).
        options: Default::default(),
    }
    .run(
        |fp| {
            (*sink.borrow_mut())(progress_dto(
                fp.index,
                fp.total_files,
                fp.progress.clone(),
                operation_total,
                Vec::new(),
                None,
                fp.percent,
            ))
            .map_err(chess_browser_core::ChessBrowserError::Other)
        },
        // Emitted right after each file so completion events stay
        // interleaved with the run's progress ticks. A channel failure here
        // aborts the run, exactly like a failure during the ticks above.
        |outcome| {
            let dto = file_report_dto(outcome);
            let result = (*sink.borrow_mut())(progress_dto(
                reports.len(),
                total_files,
                completed_progress(&dto),
                operation_total,
                dto.errors.clone(),
                dto.error.clone(),
                100,
            ));
            reports.push(dto);
            result.map_err(chess_browser_core::ChessBrowserError::Other)
        },
    )
    .map_err(|e| e.to_string())?;
    if outcome.aborted {
        return Err(TASK_CANCELLED.to_string());
    }

    // Compaction is best-effort. A failed compaction leaves the indexes marked
    // dirty; the next search rebuilds them without discarding import results.
    let _ = db.finish_import(cancel);
    Ok(reports)
}

fn file_report_dto(outcome: &chess_browser_core::import_pipeline::FileOutcome) -> IngestReportDto {
    match &outcome.report {
        Some(report) => IngestReportDto {
            file: report.file.to_string_lossy().to_string(),
            games_added: report.games_added,
            games_restored: report.games_restored,
            games_skipped: report.games_skipped,
            errors: report.errors.clone(),
            error: None,
        },
        None => IngestReportDto {
            file: outcome.path.to_string_lossy().to_string(),
            games_added: 0,
            games_restored: 0,
            games_skipped: 0,
            errors: Vec::new(),
            error: outcome.error.clone(),
        },
    }
}

fn completed_progress(dto: &IngestReportDto) -> ImportProgress {
    ImportProgress {
        file: std::path::PathBuf::from(&dto.file),
        phase: chess_browser_core::ImportPhase::Completed,
        completed: 1,
        total: Some(1),
        games_added: dto.games_added,
        games_restored: dto.games_restored,
        games_skipped: dto.games_skipped,
        errors: dto.errors.len(),
    }
}

fn progress_dto(
    file_index: usize,
    total_files: usize,
    progress: ImportProgress,
    operation_total: u64,
    errors: Vec<(usize, String)>,
    error: Option<String>,
    file_work: u64,
) -> ImportProgressDto {
    ImportProgressDto {
        phase: progress.phase.as_str().to_string(),
        file_index,
        total_files,
        file: progress.file.to_string_lossy().to_string(),
        completed: progress.completed,
        total: progress.total,
        completed_work: file_index as u64 + file_work,
        total_work: operation_total,
        games_added: progress.games_added,
        games_restored: progress.games_restored,
        games_skipped: progress.games_skipped,
        error_count: progress.errors,
        errors,
        error,
    }
}
