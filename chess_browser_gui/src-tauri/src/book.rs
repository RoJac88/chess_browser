//! Tauri commands backing the Book tab (opening explorer): index usability
//! status and per-position move statistics from the reference database.
//!
//! Both commands are deliberately rebuild-free: they open the database
//! read-only and answer from the exact position index as it is, so browsing
//! a stale or dirty index never blocks on a full rebuild (the caller decides
//! that from [`book_index_status`], usually by starting a maintenance task).
//!
//! `book_moves` auto-cancels the previous in-flight query for the same
//! database path: each call swaps a fresh [`AtomicBool`] into
//! [`AppState::book_cancels`] and cancels the superseded one. Core polls the
//! flag at batch boundaries and aborts with a `cancelled` error the frontend
//! silently drops, so fast scrolling through the first moves never stacks
//! full scans.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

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
    state: tauri::State<'_, crate::AppState>,
    path: String,
    fen: String,
    limit: Option<u32>,
) -> Result<BookPositionStatsDto, CommandError> {
    // Swap in a fresh cancel flag; supersede the previous query for path.
    // The registry is `Arc<Mutex<..>>` so the reap below can run after
    // `.await` without holding the request-scoped `State` guard.
    let registry = state.book_cancels.clone();
    let cancel = Arc::new(AtomicBool::new(false));
    if let Ok(mut guard) = registry.lock() {
        if let Some(prev) = guard.insert(path.clone(), Arc::clone(&cancel)) {
            prev.store(true, Ordering::Relaxed);
        }
    }
    let result = tauri::async_runtime::spawn_blocking({
        let cancel = Arc::clone(&cancel);
        let path = path.clone();
        move || {
        // If a newer query already superseded us before we started, abort
        // without opening the database at all.
        if cancel.load(Ordering::Relaxed) {
            return Err(CommandError::new(
                "cancelled",
                "Query superseded by a newer request",
            ));
        }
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
        db.book_position_stats_with_cancel(&fen, limit, Some(cancel.as_ref()))
            .map(BookPositionStatsDto::from)
            .map_err(cmd_error)
        }
    })
    .await
    .map_err(task_panicked)?;
    // Reap our flag when still current so the registry does not grow across
    // tab sessions. A newer query has already replaced its own flag by now,
    // in which case this removal is skipped via pointer comparison.
    if let Ok(mut guard) = registry.lock() {
        if guard.get(&path).is_some_and(|cur| Arc::ptr_eq(cur, &cancel)) {
            guard.remove(&path);
        }
    }
    result
}
