use std::path::Path;
use std::sync::atomic::Ordering;

use chess_browser_core::{ChessBrowserError, Database, ImportPhase, ImportProgress};
use tauri::Emitter;

use crate::dto::{GamesChangedDto, ImportProgressDto, IngestReportDto};

pub fn run_import(
    db_path: String,
    pgn_paths: Vec<String>,
    cancel: Option<&std::sync::atomic::AtomicBool>,
    mut on_progress: impl FnMut(ImportProgressDto) -> Result<(), String>,
) -> Result<Vec<IngestReportDto>, String> {
    let path = Path::new(&db_path).to_path_buf();
    let mut db =
        Database::open_existing(path).map_err(|e| format!("Failed to open database: {}", e))?;
    let total = pgn_paths.len();
    let operation_total = total as u64;
    let mut reports = Vec::new();
    let deleted = db
        .deleted_ids()
        .map_err(|e| format!("Failed to load deleted IDs: {}", e))?;
    for (index, pgn_path) in pgn_paths.iter().enumerate() {
        let result =
            db.ingest_pgn_with_progress_cancel(Path::new(pgn_path), cancel, &deleted, |progress| {
                let file_work = match progress.phase {
                    ImportPhase::Opening => 0,
                    ImportPhase::Parsing | ImportPhase::Persisting => {
                        let total = progress.total.unwrap_or(1).max(1);
                        let ratio = progress.completed.min(total) as f64 / total as f64;
                        match progress.phase {
                            ImportPhase::Parsing => (ratio * 50.0) as u64,
                            ImportPhase::Persisting => 50 + (ratio * 50.0) as u64,
                            _ => 0,
                        }
                    }
                    ImportPhase::Completed => 100,
                };
                on_progress(progress_dto(
                    index,
                    total,
                    progress,
                    operation_total,
                    Vec::new(),
                    None,
                    file_work,
                ))
                .map_err(ChessBrowserError::Other)
            });
        let dto = match result {
            Ok(report) => IngestReportDto {
                file: report.file.to_string_lossy().to_string(),
                games_added: report.games_added,
                games_restored: report.games_restored,
                games_skipped: report.games_skipped,
                errors: report.errors,
                error: None,
            },
            Err(e) => IngestReportDto {
                file: pgn_path.clone(),
                games_added: 0,
                games_restored: 0,
                games_skipped: 0,
                errors: Vec::new(),
                error: Some(format!("Failed to import {}: {}", pgn_path, e)),
            },
        };
        on_progress(progress_dto(
            index,
            total,
            ImportProgress {
                file: Path::new(pgn_path).to_path_buf(),
                phase: ImportPhase::Completed,
                completed: 1,
                total: Some(1),
                games_added: dto.games_added,
                games_restored: dto.games_restored,
                games_skipped: dto.games_skipped,
                errors: dto.errors.len(),
            },
            operation_total,
            dto.errors.clone(),
            dto.error.clone(),
            100,
        ))?;
        reports.push(dto);
    }
    // Compaction is best-effort. A failed compaction leaves the indexes marked
    // dirty; the next search rebuilds them without discarding import results.
    let _ = db.finish_import(cancel);
    Ok(reports)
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
    let phase = match progress.phase {
        ImportPhase::Opening => "opening",
        ImportPhase::Parsing => "parsing",
        ImportPhase::Persisting => "persisting",
        ImportPhase::Completed => "completed",
    };
    ImportProgressDto {
        phase: phase.to_string(),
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

#[tauri::command]
pub async fn import_pgns(
    db_path: String,
    pgn_paths: Vec<String>,
    state: tauri::State<'_, crate::AppState>,
    app: tauri::AppHandle,
) -> Result<Vec<IngestReportDto>, String> {
    state.bump_generation();
    let import_path = db_path.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        run_import(import_path, pgn_paths, None, |_| Ok(()))
    })
    .await
    .map_err(|e| format!("Import task panicked: {}", e))
    .and_then(|r| r);
    if result.is_ok() {
        let _ = app.emit("games-changed", GamesChangedDto { path: db_path });
    }
    result
}

#[tauri::command]
pub async fn import_pgns_with_progress(
    db_path: String,
    pgn_paths: Vec<String>,
    on_progress: tauri::ipc::Channel<ImportProgressDto>,
    state: tauri::State<'_, crate::AppState>,
    app: tauri::AppHandle,
) -> Result<Vec<IngestReportDto>, String> {
    state.bump_generation();
    state.import_cancel.store(false, Ordering::Relaxed);
    let cancel = state.import_cancel.clone();
    let import_path = db_path.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        run_import(import_path, pgn_paths, Some(&cancel), |progress| {
            if cancel.load(Ordering::Relaxed) {
                return Err("Import cancelled".to_string());
            }
            on_progress
                .send(progress)
                .map_err(|e| format!("Failed to send progress: {}", e))
        })
    })
    .await
    .map_err(|e| format!("Import task panicked: {}", e))
    .and_then(|r| r);
    if result.is_ok() {
        let _ = app.emit("games-changed", GamesChangedDto { path: db_path });
    }
    result
}

#[tauri::command]
pub async fn cancel_import(state: tauri::State<'_, crate::AppState>) -> Result<(), String> {
    state.import_cancel.store(true, Ordering::Relaxed);
    Ok(())
}
