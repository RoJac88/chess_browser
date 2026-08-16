use std::path::Path;

use chess_browser_core::Database;
use tauri::Emitter;

use crate::dto::{GamesChangedDto, ImportProgressDto, IngestReportDto};

pub fn run_import(
    db_path: String,
    pgn_paths: Vec<String>,
    mut on_file_done: impl FnMut(usize, usize, bool, &IngestReportDto) -> Result<(), String>,
) -> Result<Vec<IngestReportDto>, String> {
    let path = Path::new(&db_path).to_path_buf();
    let mut db =
        Database::open_existing(path).map_err(|e| format!("Failed to open database: {}", e))?;
    let total = pgn_paths.len();
    let mut reports = Vec::new();
    for (index, pgn_path) in pgn_paths.iter().enumerate() {
        on_file_done(
            index,
            total,
            false,
            &IngestReportDto {
                file: pgn_path.clone(),
                games_added: 0,
                games_restored: 0,
                games_skipped: 0,
                errors: Vec::new(),
                error: None,
            },
        )?;
        let dto = match db.ingest_pgn(Path::new(pgn_path)) {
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
        on_file_done(index, total, true, &dto)?;
        reports.push(dto);
    }
    Ok(reports)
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
        run_import(import_path, pgn_paths, |_, _, _, _| Ok(()))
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
        run_import(import_path, pgn_paths, |index, total, done, dto| {
            on_progress
                .send(ImportProgressDto {
                    index,
                    total,
                    file: dto.file.clone(),
                    games_added: dto.games_added,
                    games_restored: dto.games_restored,
                    games_skipped: dto.games_skipped,
                    errors: dto.errors.clone(),
                    error: dto.error.clone(),
                    done,
                })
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
