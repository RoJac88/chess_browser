//! Per-database import defaults exposed to the properties dialog: the
//! stored compression level lives inside the database (`metadata.db`,
//! `db_settings`), so both reads and writes go through a short-lived
//! `Database` handle.

use std::path::Path;

use chess_browser_core::Database;

use crate::error::{cmd_error, CommandError, task_panicked};

/// The zstd level imports into this database use when no explicit override
/// is given; `None` when the database has no stored default (the built-in
/// default applies).
#[tauri::command]
#[specta::specta]
pub async fn get_compression_level(db_path: String) -> Result<Option<i32>, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let db =
            Database::open_reader(Path::new(&db_path).to_path_buf()).map_err(cmd_error)?;
        db.compression_level_default().map_err(cmd_error)
    })
    .await
    .map_err(task_panicked)?
}

/// Stores (`Some`) or clears (`None`) the database's default compression
/// level for imports. Returns the effective default afterwards.
#[tauri::command]
#[specta::specta]
pub async fn set_compression_level(
    db_path: String,
    level: Option<i32>,
) -> Result<Option<i32>, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut db =
            Database::open_writer(Path::new(&db_path).to_path_buf()).map_err(cmd_error)?;
        db.set_compression_level_default(level).map_err(cmd_error)?;
        db.compression_level_default().map_err(cmd_error)
    })
    .await
    .map_err(task_panicked)?
}
