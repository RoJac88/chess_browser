use std::path::Path;

use chess_browser_core::{ChessBrowserError, Database, ImportPhase, ImportProgress};
use tauri::Emitter;

use crate::dto::{GamesChangedDto, ImportProgressDto, IngestReportDto};

pub fn run_import(
    db_path: String,
    pgn_paths: Vec<String>,
    mut on_progress: impl FnMut(ImportProgressDto) -> Result<(), String>,
) -> Result<Vec<IngestReportDto>, String> {
    let path = Path::new(&db_path).to_path_buf();
    let mut db =
        Database::open_existing(path).map_err(|e| format!("Failed to open database: {}", e))?;
    let total = pgn_paths.len();
    let game_totals: Vec<u64> = pgn_paths
        .iter()
        .map(|path| chess_browser_core::estimate_game_count(Path::new(path)).unwrap_or(0))
        .collect();
    let file_work_totals: Vec<u64> = game_totals.iter().map(|games| games * 2 + 1).collect();
    let operation_total: u64 = file_work_totals.iter().sum();
    let mut reports = Vec::new();
    for (index, pgn_path) in pgn_paths.iter().enumerate() {
        let work_offset: u64 = file_work_totals[..index].iter().sum();
        let result = db.ingest_pgn_with_progress(Path::new(pgn_path), |progress| {
            on_progress(progress_dto(
                index,
                total,
                progress,
                game_totals[index],
                work_offset,
                operation_total,
                Vec::new(),
                None,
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
            game_totals[index],
            work_offset,
            operation_total,
            dto.errors.clone(),
            dto.error.clone(),
        ))?;
        reports.push(dto);
    }
    Ok(reports)
}

fn progress_dto(
    file_index: usize,
    total_files: usize,
    progress: ImportProgress,
    file_games: u64,
    work_offset: u64,
    operation_total: u64,
    errors: Vec<(usize, String)>,
    error: Option<String>,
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
        completed_work: work_offset
            + crate::paste::phase_work(progress.phase, progress.completed, file_games),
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
    let import_path = db_path.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        run_import(import_path, pgn_paths, |_| Ok(()))
    })
    .await
    .map_err(|e| format!("Import task panicked: {}", e))
    .and_then(|r| r);
    state.games_cache.lock().unwrap().remove(&db_path);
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
    let import_path = db_path.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        run_import(import_path, pgn_paths, |progress| {
            on_progress
                .send(progress)
                .map_err(|e| format!("Failed to send progress: {}", e))
        })
    })
    .await
    .map_err(|e| format!("Import task panicked: {}", e))
    .and_then(|r| r);
    state.games_cache.lock().unwrap().remove(&db_path);
    if result.is_ok() {
        let _ = app.emit("games-changed", GamesChangedDto { path: db_path });
    }
    result
}
