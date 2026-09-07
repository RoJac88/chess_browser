//! Tauri commands backing the Book tab (opening explorer): index usability
//! status and per-position move statistics from the reference database.
//!
//! Both commands are deliberately rebuild-free: they open the database
//! read-only and answer from the exact position index as it is, so browsing
//! a stale or dirty index never blocks on a full rebuild (the caller decides
//! that from [`book_index_status`], usually by starting a maintenance task).

use std::path::Path;

use chess_browser_core::{BookIndexState, Database};

use crate::dto::{BookIndexStatusDto, BookPositionStatsDto};
use crate::error::{cmd_error, CommandError, task_panicked};

/// Default cap on the per-move rows a single `book_moves` response carries.
/// Totals always cover the whole position regardless of this bound.
const DEFAULT_MOVE_LIMIT: usize = 50;

#[tauri::command]
#[specta::specta]
pub async fn book_index_status(path: String) -> Result<BookIndexStatusDto, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let db = Database::open_reader(Path::new(&path).to_path_buf()).map_err(cmd_error)?;
        db.book_index_status().map(BookIndexStatusDto::from).map_err(cmd_error)
    })
    .await
    .map_err(task_panicked)?
}

#[tauri::command]
#[specta::specta]
pub async fn book_moves(
    path: String,
    fen: String,
    limit: Option<u32>,
) -> Result<BookPositionStatsDto, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let db = Database::open_reader(Path::new(&path).to_path_buf()).map_err(cmd_error)?;
        if db.book_index_status().map_err(cmd_error)?.state == BookIndexState::Missing {
            return Err(CommandError::new(
                "index_missing",
                "The position index of this database has not been built yet",
            ));
        }
        // The IPC/TS contract is `number`: per-position move caps cannot
        // approach the u32 range, so the command takes u32 and widens for
        // the core query API.
        let limit = limit.map_or(DEFAULT_MOVE_LIMIT, |v| v as usize);
        db.book_position_stats(&fen, limit)
            .map(BookPositionStatsDto::from)
            .map_err(cmd_error)
    })
    .await
    .map_err(task_panicked)?
}
