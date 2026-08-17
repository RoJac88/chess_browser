use std::fs;
use std::path::Path;

use chess_browser_core::{Database, PgnDatabase};

use crate::dto::{
    FavoriteEntry, FavoriteStatus, FilePropertiesDto, FsEntry, FsEntryType, ImportedFileDto,
    IndexDto,
};
use crate::error::cmd_error;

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

fn database_display_name(name: impl Into<String>) -> String {
    let name = name.into();
    if name.len() >= 5 && name[name.len() - 5..].eq_ignore_ascii_case(".cbdb") {
        name[..name.len() - 5].to_string()
    } else {
        name
    }
}

fn database_path(parent_path: &str, name: &str) -> (String, std::path::PathBuf) {
    let name = if name.to_ascii_lowercase().ends_with(".cbdb") {
        name.to_string()
    } else {
        format!("{name}.cbdb")
    };
    let path = Path::new(parent_path).join(&name);
    (name, path)
}

#[tauri::command]
pub fn list_directory(path: String) -> Result<Vec<FsEntry>, String> {
    let dir = Path::new(&path);
    if !dir.is_dir() {
        return Err(format!("Not a directory: {}", path));
    }

    let mut entries = Vec::new();
    let read_dir = fs::read_dir(dir).map_err(|e| format!("Failed to read directory: {}", e))?;

    for entry in read_dir {
        let entry = entry.map_err(|e| format!("Failed to read entry: {}", e))?;
        let name = entry.file_name();
        let name = name.to_string_lossy().to_string();

        if name.starts_with('.') {
            continue;
        }

        let entry_path = entry.path();
        let full_path = display_path(&entry_path);

        if entry_path.is_dir() {
            let is_db =
                entry_path.join("games.idx").exists() && entry_path.join("games.dat").exists();
            entries.push(FsEntry {
                name: if is_db {
                    database_display_name(name)
                } else {
                    name
                },
                path: full_path,
                entry_type: if is_db {
                    FsEntryType::Database
                } else {
                    FsEntryType::Directory
                },
                // Recursive directory sizes make every navigation scan the entire subtree.
                size_bytes: None,
            });
        } else if name.ends_with(".pgn") {
            entries.push(FsEntry {
                name,
                path: full_path,
                entry_type: FsEntryType::PgnFile,
                size_bytes: Some(entry_size(&entry_path)),
            });
        }
    }

    entries.sort_by(|a, b| {
        let order = |ty: &FsEntryType| -> u8 {
            match ty {
                FsEntryType::Database => 0,
                FsEntryType::Directory => 1,
                FsEntryType::PgnFile => 2,
            }
        };
        let cmp = order(&a.entry_type).cmp(&order(&b.entry_type));
        if cmp != std::cmp::Ordering::Equal {
            return cmp;
        }
        a.name.to_lowercase().cmp(&b.name.to_lowercase())
    });

    Ok(entries)
}

#[tauri::command]
pub fn get_default_directory() -> Result<String, String> {
    dirs::home_dir()
        .map(|p| display_path(&p))
        .ok_or_else(|| "Could not determine home directory".to_string())
}

#[tauri::command]
pub async fn open_database(path: String) -> Result<(), crate::error::CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let db_path = Path::new(&path).to_path_buf();
        Database::open_existing(db_path)
            .map(|_| ())
            .map_err(cmd_error)
    })
    .await
    .map_err(|e| crate::error::CommandError::new("task_failed", format!("Task panicked: {e}")))?
}

#[tauri::command]
pub fn create_database(parent_path: String, name: String) -> Result<FsEntry, String> {
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err("Database name cannot be empty".to_string());
    }
    if name == "."
        || name == ".."
        || name.starts_with('.')
        || name.contains('/')
        || name.contains('\\')
    {
        return Err(format!("Invalid database name: {}", name));
    }

    let (name, dir) = database_path(&parent_path, &name);
    if dir.exists() {
        return Err(format!("{} already exists", name));
    }

    chess_browser_core::Database::create(dir.clone())
        .map_err(|e| format!("Failed to create database: {}", e))?;

    Ok(FsEntry {
        name: database_display_name(name),
        path: display_path(&dir),
        entry_type: FsEntryType::Database,
        size_bytes: Some(entry_size(&dir)),
    })
}

#[tauri::command]
pub fn create_pgn_database(parent_path: String, name: String) -> Result<FsEntry, String> {
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err("PGN database name cannot be empty".to_string());
    }
    if name == "."
        || name == ".."
        || name.starts_with('.')
        || name.contains('/')
        || name.contains('\\')
    {
        return Err(format!("Invalid PGN database name: {}", name));
    }

    let name = if name.to_ascii_lowercase().ends_with(".pgn") {
        name
    } else {
        format!("{}.pgn", name)
    };
    let path = Path::new(&parent_path).join(&name);
    if path.exists() {
        return Err(format!("{} already exists", name));
    }

    fs::File::create(&path).map_err(|e| format!("Failed to create PGN database: {}", e))?;

    Ok(FsEntry {
        name,
        path: display_path(&path),
        entry_type: FsEntryType::PgnFile,
        size_bytes: Some(0),
    })
}

#[tauri::command]
pub fn create_folder(parent_path: String, name: String) -> Result<FsEntry, String> {
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err("Folder name cannot be empty".to_string());
    }
    if name == "."
        || name == ".."
        || name.starts_with('.')
        || name.contains('/')
        || name.contains('\\')
    {
        return Err(format!("Invalid folder name: {}", name));
    }

    let dir = Path::new(&parent_path).join(&name);
    if dir.exists() {
        return Err(format!("{} already exists", name));
    }

    fs::create_dir(&dir).map_err(|e| format!("Failed to create folder: {}", e))?;

    Ok(FsEntry {
        name,
        path: display_path(&dir),
        entry_type: FsEntryType::Directory,
        size_bytes: Some(0),
    })
}

#[tauri::command]
pub fn resolve_favorites(paths: Vec<String>) -> Vec<FavoriteEntry> {
    let mut entries = Vec::new();
    for path_str in paths {
        let path = Path::new(&path_str);
        let name = match path.file_name() {
            Some(n) => n.to_string_lossy().to_string(),
            None => continue,
        };
        let is_pgn = path_str.to_ascii_lowercase().ends_with(".pgn");
        let entry_type = if is_pgn {
            FsEntryType::PgnFile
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
            Ok(metadata) if is_pgn && metadata.is_file() => {
                match PgnDatabase::open_existing(path) {
                    Ok(_) => (FavoriteStatus::Available, None),
                    Err(error) => favorite_status(error.to_string()),
                }
            }
            Ok(metadata) if !is_pgn && metadata.is_dir() => {
                match Database::open_existing(path.to_path_buf()) {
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

#[tauri::command]
pub async fn get_file_properties(path: String) -> Result<FilePropertiesDto, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let path_buf = Path::new(&path).to_path_buf();
        let raw_name = path_buf
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| path.clone());

        let meta =
            std::fs::metadata(&path_buf).map_err(|e| format!("Failed to read metadata: {}", e))?;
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

        let is_database = path_buf.is_dir()
            && path_buf.join("games.idx").exists()
            && path_buf.join("games.dat").exists();

        if is_database {
            let props =
                chess_browser_core::Database::inspect(&path_buf).map_err(|e| e.to_string())?;
            let imported_files = props
                .imported_files
                .into_iter()
                .map(|f| ImportedFileDto {
                    name: f
                        .path
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_default(),
                    path: display_path(&f.path),
                    exists: f.exists,
                    size_bytes: f.size_bytes,
                })
                .collect();
            let indexes = props
                .indexes
                .into_iter()
                .map(|i| IndexDto {
                    name: i.name,
                    size_bytes: i.size_bytes,
                })
                .collect();
            return Ok(FilePropertiesDto {
                name: database_display_name(raw_name),
                path,
                entry_type: "database".to_string(),
                size_bytes,
                created_at,
                game_count: props.game_count,
                imported_files,
                indexes,
            });
        }

        if path_buf.is_file() && raw_name.to_lowercase().ends_with(".pgn") {
            let game_count =
                chess_browser_core::count_games(&path_buf).map_err(|e| e.to_string())?;
            return Ok(FilePropertiesDto {
                name: raw_name,
                path,
                entry_type: "pgn_file".to_string(),
                size_bytes,
                created_at,
                game_count,
                imported_files: Vec::new(),
                indexes: Vec::new(),
            });
        }

        Err("Path is not a PGN file or chess browser database".to_string())
    })
    .await
    .map_err(|e| format!("Task panicked: {e}"))?
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn display_path_uses_forward_slashes() {
        assert_eq!(display_path(Path::new(r"C:\Users\Chess")), "C:/Users/Chess");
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

        let entries = list_directory(root.to_string_lossy().into_owned()).expect("list directory");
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

        let entries = list_directory(root.to_string_lossy().into_owned()).expect("list directory");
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
}
