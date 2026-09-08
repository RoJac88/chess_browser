use std::fs;
use std::path::{Path, PathBuf};

use chess_browser_core::{Database, DirectoryEntryKind, is_database_dir};

use crate::dto::{
    CompressionStatsDto, DeepChecksDto, EntryMoveReport, EntryOperationFailure,
    EntryOperationReport, FavoriteEntry, FavoriteStatus, FilePropertiesDto, FsEntry, FsEntryType,
    ImportedFileDto, IndexDto, IntegrityProblemDto, PinnedFolderEntry, SourcePresenceDto,
};
use crate::error::{cmd_error, io_error_code, task_panicked, CommandError};

fn directory_size(path: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(path) else {
        return 0;
    };
    entries
        .filter_map(Result::ok)
        .map(|entry| {
            let path = entry.path();
            if path.is_dir() {
                directory_size(&path)
            } else {
                entry.metadata().map(|metadata| metadata.len()).unwrap_or(0)
            }
        })
        .sum()
}

fn entry_size(path: &Path) -> u64 {
    if path.is_dir() {
        directory_size(path)
    } else {
        fs::metadata(path)
            .map(|metadata| metadata.len())
            .unwrap_or(0)
    }
}

fn display_path(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

fn compression_dto(stats: chess_browser_core::CompressionStats) -> CompressionStatsDto {
    let saved = stats.saved_bytes();
    CompressionStatsDto {
        records: stats.records,
        compressed_records: stats.compressed_records,
        stored_bytes: stats.stored_bytes,
        uncompressed_bytes: stats.uncompressed_bytes,
        saved_bytes: saved,
        ratio_percent: if stats.uncompressed_bytes == 0 {
            0
        } else {
            ((saved as f64 / stats.uncompressed_bytes as f64) * 100.0).round() as u32
        },
    }
}

fn database_display_name(name: impl Into<String>) -> String {
    let name = name.into();
    // Slicing at `name.len() - 5` would panic when the index lands inside a
    // multi-byte UTF-8 character, so match the suffix boundary-safely.
    match name.rsplit_once('.') {
        Some((stem, extension)) if extension.eq_ignore_ascii_case("cbdb") => stem.to_string(),
        _ => name,
    }
}

fn database_path(parent_path: &str, name: &str) -> (String, std::path::PathBuf) {
    let name = with_extension_suffix(name, "cbdb");
    let path = Path::new(parent_path).join(&name);
    (name, path)
}

fn with_extension_suffix(name: &str, extension: &str) -> String {
    if name
        .to_ascii_lowercase()
        .ends_with(&format!(".{extension}"))
    {
        name.to_string()
    } else {
        format!("{name}.{extension}")
    }
}

fn validate_entry_name(kind: &str, name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(format!("{kind} name cannot be empty"));
    }
    if name == "."
        || name == ".."
        || name.starts_with('.')
        || name.contains('/')
        || name.contains('\\')
    {
        return Err(format!("Invalid {kind} name: {name}"));
    }
    Ok(name.to_string())
}

fn entry_type_of(path: &Path) -> FsEntryType {
    if path.is_dir() {
        if is_database_dir(path) {
            FsEntryType::Database
        } else {
            FsEntryType::Directory
        }
    } else if chess_browser_core::is_chessbase_path(path) {
        FsEntryType::Chessbase
    } else {
        FsEntryType::PgnFile
    }
}

fn entry_modified_ms(path: &Path) -> Option<u64> {
    fs::metadata(path)
        .ok()?
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .map(|d| d.as_millis() as u64)
}

fn fs_entry_for(path: &Path) -> FsEntry {
    let raw_name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| display_path(path));
    let entry_type = entry_type_of(path);
    let size_bytes = match entry_type {
        FsEntryType::Directory => None,
        _ => Some(entry_size(path)),
    };
    FsEntry {
        name: match entry_type {
            FsEntryType::Database => database_display_name(raw_name),
            _ => raw_name,
        },
        path: display_path(path),
        entry_type,
        size_bytes,
        modified_ms: entry_modified_ms(path),
    }
}

/// Folders that are plain directories may only be removed while they are
/// empty; deleting non-empty folders by hand is considered too risky.
fn validate_deletable(path: &Path) -> Result<(), String> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|e| format!("Could not access {}: {}", display_path(path), e))?;
    if metadata.is_dir() && !is_database_dir(path) && !is_dir_empty(path)? {
        return Err(format!("Folder is not empty: {}", display_path(path)));
    }
    Ok(())
}

fn is_dir_empty(path: &Path) -> Result<bool, String> {
    let mut entries = fs::read_dir(path).map_err(|e| format!("Failed to read directory: {}", e))?;
    Ok(entries.next().is_none())
}

async fn run_blocking<T, E, F>(operation: F) -> Result<T, CommandError>
where
    F: FnOnce() -> Result<T, E> + Send + 'static,
    T: Send + 'static,
    E: Into<CommandError> + Send + 'static,
{
    // Worker layers keep their own error types (`String` plumbing,
    // `CommandError`, `ChessBrowserError`); conversion happens here at the
    // command boundary.
    tauri::async_runtime::spawn_blocking(operation)
        .await
        .map_err(task_panicked)?
        .map_err(Into::into)
}

fn list_directory_raw(path: &str) -> Result<Vec<FsEntry>, CommandError> {
    let entries = chess_browser_core::list_directory(Path::new(path)).map_err(cmd_error)?;
    Ok(entries
        .into_iter()
        .map(|entry| FsEntry {
            name: match entry.kind {
                DirectoryEntryKind::Database => database_display_name(entry.name),
                _ => entry.name,
            },
            path: display_path(&entry.path),
            entry_type: match entry.kind {
                DirectoryEntryKind::Database => FsEntryType::Database,
                DirectoryEntryKind::Chessbase => FsEntryType::Chessbase,
                DirectoryEntryKind::Directory => FsEntryType::Directory,
                DirectoryEntryKind::PgnFile => FsEntryType::PgnFile,
                DirectoryEntryKind::Executable => FsEntryType::Executable,
            },
            size_bytes: entry.size_bytes,
            modified_ms: entry.modified_ms,
        })
        .collect())
}

#[tauri::command]
#[specta::specta]
pub async fn list_directory(path: String) -> Result<Vec<FsEntry>, CommandError> {
    // Listing runs off the main thread: stats on a slow or dead network mount
    // (CIFS/autofs) can block for many seconds each and must never freeze the
    // UI, which used to look like an app crash.
    let clipboard_path = display_path(&crate::clipboard::app_clipboard_file_path());
    tauri::async_runtime::spawn_blocking(move || {
        let mut entries = list_directory_raw(&path)?;
        if !clipboard_path.is_empty() {
            entries.retain(|e| e.path != clipboard_path);
        }
        Ok(entries)
    })
    .await
    .map_err(task_panicked)?
}

#[tauri::command]
#[specta::specta]
pub async fn entry_info(path: String) -> Result<FsEntry, CommandError> {
    // Same reasoning as `list_directory`: the path may live on a slow or
    // dead network mount, so never probe it on the main thread.
    tauri::async_runtime::spawn_blocking(move || {
        let path = Path::new(&path);
        if !path.exists() {
            return Err(CommandError::new(
                "not_found",
                format!("Path does not exist: {}", display_path(path)),
            ));
        }
        Ok(fs_entry_for(path))
    })
    .await
    .map_err(task_panicked)?
}

#[tauri::command]
#[specta::specta]
pub fn get_default_directory() -> Result<String, CommandError> {
    std::env::home_dir()
        .map(|p| display_path(&p))
        .ok_or_else(|| CommandError::new("error", "Could not determine home directory"))
}

#[tauri::command]
#[specta::specta]
pub async fn open_database(path: String) -> Result<(), crate::error::CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let db_path = Path::new(&path).to_path_buf();
        if chess_browser_core::is_chessbase_path(&db_path) {
            chess_browser_core::ChessbaseDb::open(&db_path)
                .map(|_| ())
                .map_err(cmd_error)
        } else {
            Database::open_reader(db_path).map(|_| ()).map_err(cmd_error)
        }
    })
    .await
    .map_err(crate::error::task_panicked)?
}

#[tauri::command]
#[specta::specta]
pub fn create_database(parent_path: String, name: String) -> Result<FsEntry, CommandError> {
    let name = validate_entry_name("Database", &name)?;

    let (name, dir) = database_path(&parent_path, &name);
    if dir.exists() {
        return Err(CommandError::new(
            "error",
            format!("{} already exists", name),
        ));
    }

    chess_browser_core::Database::create(dir.clone()).map_err(|e| {
        // Preserve the legacy display text while classifying the failure the
        // way `cmd_error` would for a plain I/O problem.
        let message = format!("Failed to create database: {e}");
        match &e {
            chess_browser_core::ChessBrowserError::Io(io) => {
                CommandError::new(io_error_code(io.kind()), message)
            }
            _ => CommandError::new("error", message),
        }
    })?;

    Ok(FsEntry {
        name: database_display_name(name),
        path: display_path(&dir),
        entry_type: FsEntryType::Database,
        size_bytes: Some(entry_size(&dir)),
        modified_ms: entry_modified_ms(&dir),
    })
}

#[tauri::command]
#[specta::specta]
pub fn create_pgn_database(parent_path: String, name: String) -> Result<FsEntry, CommandError> {
    let name = with_extension_suffix(&validate_entry_name("PGN database", &name)?, "pgn");
    let path = Path::new(&parent_path).join(&name);
    if path.exists() {
        return Err(CommandError::new(
            "error",
            format!("{} already exists", name),
        ));
    }

    fs::File::create(&path).map_err(|e| {
        CommandError::new(
            io_error_code(e.kind()),
            format!("Failed to create PGN database: {e}"),
        )
    })?;

    Ok(FsEntry {
        name,
        path: display_path(&path),
        entry_type: FsEntryType::PgnFile,
        size_bytes: Some(0),
        modified_ms: entry_modified_ms(&path),
    })
}

#[tauri::command]
#[specta::specta]
pub async fn create_folder(parent_path: String, name: String) -> Result<FsEntry, CommandError> {
    // Off the main thread: the parent may be a slow or dead network mount.
    run_blocking(move || create_folder_sync(&parent_path, &name)).await
}

fn create_folder_sync(parent_path: &str, name: &str) -> Result<FsEntry, CommandError> {
    let name = validate_entry_name("Folder", name)?;

    let dir = Path::new(parent_path).join(&name);
    if dir.exists() {
        return Err(CommandError::new(
            "error",
            format!("{} already exists", name),
        ));
    }

    fs::create_dir(&dir).map_err(|e| {
        CommandError::new(
            io_error_code(e.kind()),
            format!("Failed to create folder: {e}"),
        )
    })?;

    Ok(FsEntry {
        name,
        path: display_path(&dir),
        entry_type: FsEntryType::Directory,
        size_bytes: None,
        modified_ms: entry_modified_ms(&dir),
    })
}

#[tauri::command]
#[specta::specta]
pub async fn rename_entry(
    state: tauri::State<'_, crate::AppState>,
    path: String,
    new_name: String,
) -> Result<FsEntry, CommandError> {
    let original = path.clone();
    let result = run_blocking(move || rename_entry_sync(&path, &new_name)).await;
    // The old path (and anything below it) is gone either way; a failed
    // rename merely costs one re-aggregation later.
    state
        .entity_cache
        .drop_paths(std::slice::from_ref(&original));
    state.pgn_sessions.drop_paths(std::slice::from_ref(&original));
    state
        .chessbase_sessions
        .drop_paths(std::slice::from_ref(&original));
    result
}

fn rename_entry_sync(path: &str, new_name: &str) -> Result<FsEntry, String> {
    let source = PathBuf::from(path);
    if !source.exists() {
        return Err(format!("Path does not exist: {}", path));
    }
    let raw_name = validate_entry_name("Entry", new_name)?;
    let parent = source
        .parent()
        .ok_or_else(|| format!("Cannot rename {}", display_path(&source)))?;
    let final_name = match entry_type_of(&source) {
        FsEntryType::Database => with_extension_suffix(&raw_name, "cbdb"),
        FsEntryType::PgnFile => with_extension_suffix(&raw_name, "pgn"),
        FsEntryType::Chessbase => {
            return Err("ChessBase databases are read-only and cannot be renamed".into())
        }
        FsEntryType::Directory | FsEntryType::Executable => raw_name,
    };
    let target = parent.join(&final_name);
    if target.exists() && !is_same_file(&source, &target) {
        return Err(format!("{} already exists", final_name));
    }
    fs::rename(&source, &target)
        .map_err(|e| format!("Failed to rename {}: {}", display_path(&source), e))?;
    Ok(fs_entry_for(&target))
}

fn is_same_file(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

fn remove_entry(path: &Path) -> Result<(), String> {
    match entry_type_of(path) {
        FsEntryType::PgnFile | FsEntryType::Executable => fs::remove_file(path)
            .map_err(|e| format!("Failed to delete {}: {}", display_path(path), e)),
        // Plain folders are validated as empty beforehand; databases are
        // self-contained directories and may be removed recursively.
        FsEntryType::Directory => fs::remove_dir(path)
            .map_err(|e| format!("Failed to delete {}: {}", display_path(path), e)),
        FsEntryType::Database => fs::remove_dir_all(path)
            .map_err(|e| format!("Failed to delete {}: {}", display_path(path), e)),
        FsEntryType::Chessbase => Err(format!(
            "ChessBase databases are read-only: {}",
            display_path(path)
        )),
    }
}

#[tauri::command]
#[specta::specta]
pub async fn trash_entries(
    state: tauri::State<'_, crate::AppState>,
    paths: Vec<String>,
) -> Result<EntryOperationReport, CommandError> {
    let owned_paths = paths.clone();
    let report = run_blocking(move || trash_paths_sync(&owned_paths)).await?;
    // Drop requested paths rather than succeeded ones: a failed trash leaves
    // the database in place and only costs one re-aggregation later.
    state.entity_cache.drop_paths(&paths);
    state.pgn_sessions.drop_paths(&paths);
    state.chessbase_sessions.drop_paths(&paths);
    Ok(report)
}
fn trash_paths_sync(paths: &[String]) -> Result<EntryOperationReport, String> {
    let mut report = EntryOperationReport {
        succeeded: Vec::new(),
        failed: Vec::new(),
    };
    for path_str in paths {
        let path = PathBuf::from(path_str);
        if let Err(message) = validate_deletable(&path).and_then(|()| {
            trash::delete(&path).map_err(|e| format!("Failed to trash {}: {}", path_str, e))
        }) {
            report.failed.push(EntryOperationFailure {
                path: path_str.clone(),
                message,
            });
        } else {
            report.succeeded.push(path_str.clone());
        }
    }
    Ok(report)
}

#[tauri::command]
#[specta::specta]
pub async fn delete_entries(
    state: tauri::State<'_, crate::AppState>,
    paths: Vec<String>,
) -> Result<EntryOperationReport, CommandError> {
    let owned_paths = paths.clone();
    let report = run_blocking(move || delete_paths_sync(owned_paths)).await?;
    state.entity_cache.drop_paths(&paths);
    state.pgn_sessions.drop_paths(&paths);
    state.chessbase_sessions.drop_paths(&paths);
    Ok(report)
}

fn delete_paths_sync(paths: Vec<String>) -> Result<EntryOperationReport, String> {
    let mut report = EntryOperationReport {
        succeeded: Vec::new(),
        failed: Vec::new(),
    };
    for path_str in paths {
        let path = PathBuf::from(&path_str);
        if let Err(message) = validate_deletable(&path).and_then(|()| remove_entry(&path)) {
            report.failed.push(EntryOperationFailure {
                path: path_str,
                message,
            });
        } else {
            report.succeeded.push(path_str);
        }
    }
    Ok(report)
}

#[tauri::command]
#[specta::specta]
pub async fn move_entries(
    state: tauri::State<'_, crate::AppState>,
    paths: Vec<String>,
    destination_dir: String,
) -> Result<EntryMoveReport, CommandError> {
    let owned_paths = paths.clone();
    let report = run_blocking(move || move_paths_sync(&owned_paths, &destination_dir)).await?;
    // Source paths stop being valid once moved; dropping them even when the
    // move failed is harmless (one re-aggregation later).
    state.entity_cache.drop_paths(&paths);
    state.pgn_sessions.drop_paths(&paths);
    state.chessbase_sessions.drop_paths(&paths);
    Ok(report)
}

fn move_paths_sync(paths: &[String], destination_dir: &str) -> Result<EntryMoveReport, String> {
    let dest_dir = PathBuf::from(destination_dir);
    if !dest_dir.is_dir() {
        return Err(format!("Not a directory: {}", destination_dir));
    }
    let mut report = EntryMoveReport {
        moved: Vec::new(),
        failed: Vec::new(),
    };
    for path_str in paths {
        match move_entry_sync(&PathBuf::from(path_str), &dest_dir) {
            Ok(entry) => report.moved.push(entry),
            Err(message) => report.failed.push(EntryOperationFailure {
                path: path_str.clone(),
                message,
            }),
        }
    }
    Ok(report)
}

fn move_entry_sync(source: &Path, dest_dir: &Path) -> Result<FsEntry, String> {
    if !source.exists() {
        return Err(format!("Path does not exist: {}", display_path(source)));
    }
    let file_name = source
        .file_name()
        .ok_or_else(|| format!("Invalid path: {}", display_path(source)))?
        .to_string_lossy()
        .to_string();
    let target = dest_dir.join(&file_name);
    if target.exists() && !is_same_file(source, &target) {
        return Err(format!("{} already exists in destination", file_name));
    }
    if source.is_dir() && is_within(source, dest_dir) {
        return Err(format!("Cannot move {} into itself", display_path(source)));
    }
    fs::rename(source, &target)
        .map_err(|e| format!("Failed to move {}: {}", display_path(source), e))?;
    Ok(fs_entry_for(&target))
}

/// True when `candidate` is `root` itself or lives underneath it.
fn is_within(root: &Path, candidate: &Path) -> bool {
    let root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let candidate = candidate
        .canonicalize()
        .unwrap_or_else(|_| candidate.to_path_buf());
    candidate.starts_with(&root)
}

#[tauri::command]
#[specta::specta]
pub async fn resolve_favorites(paths: Vec<String>) -> Result<Vec<FavoriteEntry>, CommandError> {
    // Off the main thread: favorites can live on slow or dead network mounts,
    // and this runs at startup, where blocking used to freeze the whole app.
    run_blocking(move || -> Result<Vec<FavoriteEntry>, CommandError> {
        Ok(resolve_favorites_sync(&paths))
    })
    .await
}

fn resolve_favorites_sync(paths: &[String]) -> Vec<FavoriteEntry> {
    let mut entries = Vec::new();
    for path_str in paths {
        let path = Path::new(&path_str);
        let name = match path.file_name() {
            Some(n) => n.to_string_lossy().to_string(),
            None => continue,
        };
        let is_pgn = path_str.to_ascii_lowercase().ends_with(".pgn");
        let is_cbh = path_str.to_ascii_lowercase().ends_with(".cbh")
            || path_str.to_ascii_lowercase().ends_with(".2cbh");
        let entry_type = if is_pgn {
            FsEntryType::PgnFile
        } else if is_cbh {
            FsEntryType::Chessbase
        } else {
            FsEntryType::Database
        };
        let (status, error) = match fs::metadata(path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => (
                FavoriteStatus::Missing,
                Some(format!("Path does not exist: {}", path_str)),
            ),
            Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => (
                FavoriteStatus::AccessDenied,
                Some(format!(
                    "Permission denied while accessing {}: {}",
                    path_str, error
                )),
            ),
            Err(error) => (
                FavoriteStatus::AccessDenied,
                Some(format!("Could not access {}: {}", path_str, error)),
            ),
            Ok(metadata) if is_pgn && metadata.is_file() => (FavoriteStatus::Available, None),
            Ok(metadata) if is_cbh && metadata.is_file() => {
                match chess_browser_core::ChessbaseDb::open(path) {
                    Ok(_) => (FavoriteStatus::Available, None),
                    Err(error) => favorite_status(error.to_string()),
                }
            }
            Ok(metadata) if !is_pgn && !is_cbh && metadata.is_dir() => {
                match Database::open_reader(path.to_path_buf()) {
                    Ok(_) => (FavoriteStatus::Available, None),
                    Err(error) => favorite_status(error.to_string()),
                }
            }
            Ok(_) => (
                FavoriteStatus::Invalid,
                Some(format!("Favorite path has the wrong type: {}", path_str)),
            ),
        };
        entries.push(FavoriteEntry {
            name: if matches!(entry_type, FsEntryType::Database) {
                database_display_name(name)
            } else {
                name
            },
            path: display_path(path),
            entry_type,
            status,
            error,
        });
    }
    entries
}

fn favorite_status(message: String) -> (FavoriteStatus, Option<String>) {
    if message.contains("Permission denied") || message.contains("Could not access") {
        (FavoriteStatus::AccessDenied, Some(message))
    } else {
        (FavoriteStatus::Invalid, Some(message))
    }
}

/// Resolves pinned folder paths into explorer rows. Unlike favorites (which
/// only accept databases), every pin is expected to be a plain directory;
/// anything else renders as an error row rather than disappearing.
fn resolve_pinned_folders_sync(paths: &[String]) -> Vec<PinnedFolderEntry> {
    let mut entries = Vec::new();
    for path_str in paths {
        let path = Path::new(&path_str);
        let name = match path.file_name() {
            Some(n) => n.to_string_lossy().to_string(),
            None => display_path(path),
        };
        let normalized = display_path(path);
        let (status, error) = match fs::metadata(path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => (
                FavoriteStatus::Missing,
                Some(format!("Path does not exist: {path_str}")),
            ),
            Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => (
                FavoriteStatus::AccessDenied,
                Some(format!(
                    "Permission denied while accessing {path_str}: {error}"
                )),
            ),
            Err(error) => (
                FavoriteStatus::AccessDenied,
                Some(format!("Could not access {path_str}: {error}")),
            ),
            Ok(metadata) if metadata.is_dir() => (FavoriteStatus::Available, None),
            Ok(_) => (
                FavoriteStatus::Invalid,
                Some(format!("Pinned path is not a folder: {path_str}")),
            ),
        };
        entries.push(PinnedFolderEntry {
            name,
            path: normalized,
            entry_type: FsEntryType::Directory,
            size_bytes: None,
            modified_ms: entry_modified_ms(path),
            status,
            error,
        });
    }
    entries
}

#[tauri::command]
#[specta::specta]
pub async fn resolve_pinned_folders(
    paths: Vec<String>,
) -> Result<Vec<PinnedFolderEntry>, CommandError> {
    // Same rationale as favorites: pins can live on slow or dead mounts, so
    // resolution stays off the main thread.
    run_blocking(move || -> Result<Vec<PinnedFolderEntry>, CommandError> {
        Ok(resolve_pinned_folders_sync(&paths))
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn get_file_properties(path: String) -> Result<FilePropertiesDto, CommandError> {
    tauri::async_runtime::spawn_blocking(move || -> Result<FilePropertiesDto, CommandError> {
        let path_buf = Path::new(&path).to_path_buf();
        let raw_name = path_buf
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| path.clone());

        let meta = std::fs::metadata(&path_buf).map_err(|e| {
            CommandError::new(
                io_error_code(e.kind()),
                format!("Failed to read metadata: {e}"),
            )
        })?;
        let size_bytes = if meta.is_dir() {
            directory_size(&path_buf)
        } else {
            meta.len()
        };
        let created_at = meta
            .created()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .or_else(|| {
                meta.modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_secs())
            });

        let is_database = is_database_dir(&path_buf);

        if is_database {
            // Fast maintenance snapshot — everything stat/metadata-based:
            // format/component versions, storage breakdown, journal and
            // incremental-maintenance state, imported files. The two
            // O(database size) scans (exact compression stats, structural
            // integrity) are deferred to `get_db_deep_properties` so the
            // properties dialog opens instantly.
            let mut report =
                chess_browser_core::maintenance_report_quick(&path_buf).map_err(cmd_error)?;
            let format_version = report.status.format_version;
            let format_current = report.status.format_is_current();
            let game_count = report.status.game_count;
            let imported_files = std::mem::take(&mut report.status.imported_files)
                .into_iter()
                .map(|f| ImportedFileDto {
                    name: f
                        .path
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_default(),
                    path: display_path(&f.path),
                    file_hash: format!("{:016x}", f.file_hash),
                    presence: f.presence.map(|p| SourcePresenceDto {
                        expected: p.expected,
                        live: p.live,
                        restorable: p.restorable,
                        missing: p.missing,
                        partial: p.partial,
                    }),
                })
                .collect();
            let indexes = std::mem::take(&mut report.status.indexes)
                .into_iter()
                .map(|i| IndexDto {
                    name: i.index.directory_name().to_string(),
                    size_bytes: i.size_bytes,
                    segment_count: i.segment_count as u32,
                    dirty: i.dirty,
                })
                .collect();
            use chess_browser_core::MaintenanceReport;
            let MaintenanceReport {
                status,
                storage,
                compression,
                pending_edits,
                tombstones,
                journal,
                filters,
                integrity,
                ..
            } = report;

            return Ok(FilePropertiesDto {
                name: database_display_name(raw_name),
                path,
                entry_type: "database".to_string(),
                size_bytes,
                created_at,
                game_count,
                format_version: Some(format_version),
                format_current,
                imported_files,
                indexes,
                components: status
                    .components
                    .iter()
                    .map(|(name, version)| crate::dto::ComponentVersionDto {
                        name: name.clone(),
                        version: *version,
                    })
                    .collect(),
                deleted_games: status.deleted_games,
                storage: storage
                    .into_iter()
                    .map(|entry| crate::dto::StorageEntryDto {
                        name: entry.name,
                        size_bytes: entry.size_bytes,
                    })
                    .collect(),
                compression: compression.map(compression_dto),
                pending_edits,
                tombstones,
                journal_pending_op: journal.map(|pending| pending.op),
                filters: filters
                    .into_iter()
                    .map(|f| crate::dto::FilterCoverageDto {
                        index: f.index,
                        segments_with_filter: f.segments_with_filter,
                        total_segments: f.total_segments,
                    })
                    .collect(),
                integrity_problems: integrity
                    .problems
                    .into_iter()
                    .map(|(file, problem)| crate::dto::IntegrityProblemDto { file, problem })
                    .collect(),
                associated_files: Vec::new(),
            });
        }

        if path_buf.is_file() && chess_browser_core::is_chessbase_path(&path_buf) {
            let db = chess_browser_core::ChessbaseDb::open(&path_buf).map_err(cmd_error)?;
            let game_count = db.num_games() as u64;

            let stem = path_buf.with_extension("");
            let companions = chess_browser_core::chessbase_companion_files(&stem);
            let size_bytes = companions.iter().map(|(_, size)| *size).sum();

            let mut associated_files = companions
                .into_iter()
                .map(|(path, size_bytes)| crate::dto::StorageEntryDto {
                    name: path
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_default(),
                    size_bytes,
                })
                .collect::<Vec<_>>();
            associated_files.sort_by_key(|f| f.name.to_lowercase());

            return Ok(FilePropertiesDto {
                name: raw_name,
                path,
                entry_type: "chessbase".to_string(),
                size_bytes,
                created_at,
                game_count,
                format_version: Some(1),
                format_current: true,
                imported_files: Vec::new(),
                indexes: Vec::new(),
                components: Vec::new(),
                deleted_games: 0,
                storage: Vec::new(),
                compression: None,
                pending_edits: 0,
                tombstones: 0,
                filters: Vec::new(),
                integrity_problems: Vec::new(),
                journal_pending_op: None,
                associated_files,
            });
        }

        if path_buf.is_file() && raw_name.to_lowercase().ends_with(".pgn") {
            // P1: SectionScanner count (0.3s/500MB) vs full pgn_reader parse 8s — general.
            let file = std::fs::File::open(&path_buf).map_err(|e| {
                crate::error::CommandError::new(
                    "io_error",
                    format!("Could not open {}: {e}", path_buf.display()),
                )
            })?;
            let game_count =
                chess_browser_core::count_game_sections_reader(file).map_err(cmd_error)?;
            return Ok(FilePropertiesDto {
                name: raw_name,
                path,
                entry_type: "pgn_file".to_string(),
                size_bytes,
                created_at,
                game_count,
                format_version: None,
                format_current: false,
                imported_files: Vec::new(),
                indexes: Vec::new(),
                components: Vec::new(),
                deleted_games: 0,
                storage: Vec::new(),
                compression: None,
                pending_edits: 0,
                tombstones: 0,
                journal_pending_op: None,
                filters: Vec::new(),
                integrity_problems: Vec::new(),
                associated_files: Vec::new(),
            });
        }

        Err(CommandError::new(
            "error",
            "Path is not a PGN file or chess browser database",
        ))
    })
    .await
    .map_err(task_panicked)?
}

/// The O(database size) checks (exact compression stats over `games.dat`,
/// structural integrity over `games.idx` and the index segments) that
/// `get_file_properties` defers. Runs lock-free, so it is safe while the
/// database is open elsewhere.
#[tauri::command]
#[specta::specta]
pub async fn get_db_deep_properties(path: String) -> Result<DeepChecksDto, CommandError> {
    tauri::async_runtime::spawn_blocking(move || -> Result<DeepChecksDto, CommandError> {
        let path_buf = Path::new(&path).to_path_buf();
        let deep = chess_browser_core::maintenance_deep_checks(&path_buf).map_err(cmd_error)?;
        Ok(DeepChecksDto {
            compression: deep.compression.map(compression_dto),
            integrity_problems: deep
                .integrity
                .problems
                .into_iter()
                .map(|(file, problem)| IntegrityProblemDto { file, problem })
                .collect(),
        })
    })
    .await
    .map_err(task_panicked)?
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_root(tag: &str) -> PathBuf {
        let suffix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock before epoch")
            .as_nanos();
        let root = std::env::temp_dir().join(format!("chess-browser-{tag}-{suffix}"));
        fs::create_dir(&root).expect("create test directory");
        root
    }

    fn write_pgn(dir: &Path, name: &str) -> PathBuf {
        let path = dir.join(name);
        fs::write(&path, b"[Event \"Test\"]\n").expect("write pgn");
        path
    }

    #[test]
    fn display_path_uses_forward_slashes() {
        assert_eq!(display_path(Path::new(r"C:\Users\Chess")), "C:/Users/Chess");
    }

    #[test]
    fn database_display_name_handles_multibyte_names() {
        // Byte-slicing at len-5 used to panic when the index landed inside a
        // multi-byte character; boundary-safe matching must not.
        assert_eq!(database_display_name("データベース"), "データベース");
        assert_eq!(database_display_name("базы.cbdb"), "базы");
        assert_eq!(database_display_name("opening.cbdb"), "opening");
        assert_eq!(database_display_name("OPENING.CBDB"), "OPENING");
        assert_eq!(database_display_name("my.db"), "my.db");
        assert_eq!(database_display_name("plain"), "plain");
    }

    #[test]
    fn listing_does_not_calculate_directory_sizes() {
        let suffix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock before epoch")
            .as_nanos();
        let root = std::env::temp_dir().join(format!("chess-browser-filesystem-{suffix}"));
        fs::create_dir(&root).expect("create test directory");
        fs::create_dir(root.join("nested")).expect("create nested directory");
        fs::write(root.join("games.pgn"), b"[Event \"Test\"]\n").expect("create test file");

        let entries = list_directory_raw(&root.to_string_lossy()).expect("list directory");
        let nested = entries
            .iter()
            .find(|entry| entry.name == "nested")
            .expect("nested entry");
        let pgn = entries
            .iter()
            .find(|entry| entry.name == "games.pgn")
            .expect("pgn entry");
        assert_eq!(nested.size_bytes, None);
        assert!(pgn.size_bytes.is_some_and(|size| size > 0));

        fs::remove_dir_all(root).expect("remove test directory");
    }

    #[test]
    fn database_creation_uses_cbdb_suffix_without_duplicates() {
        let suffix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock before epoch")
            .as_nanos();
        let root = std::env::temp_dir().join(format!("chess-browser-create-{suffix}"));
        fs::create_dir(&root).expect("create test directory");

        let created = create_database(root.to_string_lossy().into_owned(), "opening".into())
            .expect("create database");
        assert_eq!(created.name, "opening");
        assert!(root.join("opening.cbdb").is_dir());

        let created = create_database(root.to_string_lossy().into_owned(), "analysis.cbdb".into())
            .expect("create database with suffix");
        assert_eq!(created.name, "analysis");
        assert!(root.join("analysis.cbdb").is_dir());

        fs::remove_dir_all(root).expect("remove test directory");
    }

    #[test]
    fn listing_hides_cbdb_but_keeps_extensionless_databases() {
        let suffix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock before epoch")
            .as_nanos();
        let root = std::env::temp_dir().join(format!("chess-browser-list-{suffix}"));
        fs::create_dir(&root).expect("create test directory");
        create_database(root.to_string_lossy().into_owned(), "new-db".into())
            .expect("create suffixed database");
        chess_browser_core::Database::create(root.join("legacy"))
            .expect("create extensionless database");

        let entries =
            list_directory_raw(&root.to_string_lossy()).expect("list directory");
        let suffixed = entries
            .iter()
            .find(|entry| entry.path.ends_with("/new-db.cbdb"))
            .expect("suffixed database entry");
        assert_eq!(suffixed.name, "new-db");
        assert!(matches!(suffixed.entry_type, FsEntryType::Database));

        let legacy = entries
            .iter()
            .find(|entry| entry.path.ends_with("/legacy"))
            .expect("legacy database entry");
        assert_eq!(legacy.name, "legacy");
        assert!(matches!(legacy.entry_type, FsEntryType::Database));

        fs::remove_dir_all(root).expect("remove test directory");
    }

    #[test]
    fn rename_appends_missing_extensions() {
        let root = temp_root("rename-suffix");

        let pgn = write_pgn(&root, "games.pgn");
        let renamed =
            rename_entry_sync(pgn.to_string_lossy().as_ref(), "old-games").expect("rename pgn");
        assert_eq!(renamed.name, "old-games.pgn");
        assert!(!pgn.exists());
        assert!(root.join("old-games.pgn").is_file());

        create_database(root.to_string_lossy().into_owned(), "opening".into())
            .expect("create database");
        let renamed = rename_entry_sync(
            root.join("opening.cbdb").to_string_lossy().as_ref(),
            "endgame",
        )
        .expect("rename database");
        assert_eq!(renamed.name, "endgame");
        assert!(matches!(renamed.entry_type, FsEntryType::Database));
        assert!(root.join("endgame.cbdb").is_dir());

        fs::create_dir(root.join("plain")).expect("create plain folder");
        rename_entry_sync(
            root.join("plain").to_string_lossy().as_ref(),
            "renamed-folder",
        )
        .expect("rename folder");
        assert!(root.join("renamed-folder").is_dir());
        assert!(!root.join("renamed-folder.pgn").exists());

        fs::remove_dir_all(root).expect("remove test directory");
    }

    #[test]
    fn rename_rejects_collisions_and_invalid_names() {
        let root = temp_root("rename-invalid");
        write_pgn(&root, "a.pgn");
        write_pgn(&root, "b.pgn");

        let error = rename_entry_sync(root.join("a.pgn").to_string_lossy().as_ref(), "b")
            .err()
            .expect("collision must fail");
        assert!(error.contains("already exists"), "unexpected: {error}");
        assert!(root.join("a.pgn").is_file());

        assert!(
            rename_entry_sync(root.join("a.pgn").to_string_lossy().as_ref(), "../escape").is_err()
        );
        assert!(rename_entry_sync(root.join("a.pgn").to_string_lossy().as_ref(), "   ").is_err());
        assert!(
            rename_entry_sync(root.join("missing.pgn").to_string_lossy().as_ref(), "x").is_err()
        );

        fs::remove_dir_all(root).expect("remove test directory");
    }

    #[test]
    fn delete_removes_files_databases_and_empty_folders_only() {
        let root = temp_root("delete");
        write_pgn(&root, "games.pgn");
        create_database(root.to_string_lossy().into_owned(), "opening".into())
            .expect("create database");
        fs::create_dir(root.join("empty-folder")).expect("create empty folder");
        fs::create_dir(root.join("full-folder")).expect("create full folder");
        write_pgn(&root.join("full-folder"), "nested.pgn");

        let report = delete_paths_sync(vec![
            root.join("games.pgn").to_string_lossy().into_owned(),
            root.join("opening.cbdb").to_string_lossy().into_owned(),
            root.join("empty-folder").to_string_lossy().into_owned(),
            root.join("full-folder").to_string_lossy().into_owned(),
        ])
        .expect("delete report");

        assert_eq!(
            report.succeeded,
            vec![
                root.join("games.pgn").to_string_lossy().into_owned(),
                root.join("opening.cbdb").to_string_lossy().into_owned(),
                root.join("empty-folder").to_string_lossy().into_owned(),
            ]
        );
        assert_eq!(report.failed.len(), 1);
        assert_eq!(
            report.failed[0].path,
            root.join("full-folder").to_string_lossy()
        );
        assert!(report.failed[0].message.contains("not empty"));
        assert!(root.join("full-folder").is_dir());
        assert!(!root.join("games.pgn").exists());
        assert!(!root.join("opening.cbdb").exists());
        assert!(!root.join("empty-folder").exists());

        fs::remove_dir_all(root).expect("remove test directory");
    }

    #[test]
    fn trash_validates_before_touching_the_recycle_bin() {
        let root = temp_root("trash-validate");
        fs::create_dir(root.join("full-folder")).expect("create full folder");
        write_pgn(&root.join("full-folder"), "nested.pgn");

        let report = trash_paths_sync(&[
            root.join("missing.pgn").to_string_lossy().into_owned(),
            root.join("full-folder").to_string_lossy().into_owned(),
        ])
        .expect("trash report");

        // Nothing may be trashed when validation fails; a missing path and a
        // non-empty folder both end up in `failed`.
        assert!(report.succeeded.is_empty());
        assert_eq!(report.failed.len(), 2);
        assert!(root.join("full-folder").is_dir());

        fs::remove_dir_all(root).expect("remove test directory");
    }

    #[test]
    fn move_into_subdirectory_with_collision_and_self_move_failures() {
        let root = temp_root("move");
        write_pgn(&root, "a.pgn");
        write_pgn(&root, "b.pgn");
        fs::create_dir(root.join("sub")).expect("create sub folder");
        write_pgn(&root.join("sub"), "a.pgn");
        fs::create_dir(root.join("parent")).expect("create parent folder");
        fs::create_dir(root.join("parent").join("child")).expect("create child folder");

        let error = move_paths_sync(
            &[root.join("parent").to_string_lossy().into_owned()],
            &root.join("parent/child").to_string_lossy(),
        )
        .expect("move report")
        .failed;
        assert_eq!(error.len(), 1);
        assert!(error[0].message.contains("into itself"));
        assert!(root.join("parent").is_dir());

        let report = move_paths_sync(
            &[
                root.join("a.pgn").to_string_lossy().into_owned(),
                root.join("b.pgn").to_string_lossy().into_owned(),
                root.join("parent").to_string_lossy().into_owned(),
            ],
            &root.join("sub").to_string_lossy(),
        )
        .expect("move report");

        assert_eq!(report.moved.len(), 2);
        assert!(report
            .moved
            .iter()
            .any(|entry| entry.path == display_path(&root.join("sub/b.pgn"))));
        assert_eq!(report.failed.len(), 1);
        assert_eq!(report.failed[0].path, root.join("a.pgn").to_string_lossy());
        assert!(report.failed[0].message.contains("already exists"));
        assert!(root.join("a.pgn").is_file(), "source stays on collision");
        assert!(root.join("sub/a.pgn").is_file());
        assert!(!root.join("b.pgn").exists());
        assert!(!root.join("parent").exists(), "sibling move succeeds");
        assert!(root.join("sub/parent").is_dir());

        fs::remove_dir_all(root).expect("remove test directory");
    }
}
