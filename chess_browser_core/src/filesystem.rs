//! Read-only directory listing for the file explorer.
//!
//! This is the explorer's one filesystem primitive: given a directory it
//! returns the visible entries classified (database / folder / PGN file) and
//! sorted the way the explorer displays them. All failures are reported as
//! typed [`ChessBrowserError`]s with the offending path, so frontends can
//! surface actionable messages for slow, permission-gated or dead network
//! mounts instead of crashing or showing generic text.

use std::fs;
use std::path::{Path, PathBuf};

use crate::database::has_database_files;
use crate::error::{ChessBrowserError, Result};

/// What a listed entry is, from the explorer's point of view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DirectoryEntryKind {
    /// A chess database directory (holds the `games.idx`/`games.dat` pair).
    Database,
    /// A read-only ChessBase database (classic CBH `*.cbh+*.cbg`, future 2CBH `*.2cbh`).
    Chessbase,
    /// Any other directory.
    Directory,
    /// A `.pgn` file.
    PgnFile,
    /// A regular file that is executable (`+x` on Unix, `.exe` on Windows).
    Executable,
}

/// One entry of a directory listing.
#[derive(Debug, Clone)]
pub struct DirectoryEntry {
    /// Raw (lossily decoded) file name, without display transformations.
    pub name: String,
    /// Full path of the entry.
    pub path: PathBuf,
    pub kind: DirectoryEntryKind,
    /// File size: for `.pgn` files the file length, for databases the
    /// recursive sum of the database directory, `None` for plain folders.
    pub size_bytes: Option<u64>,
    /// Last modification time as Unix millis (from `metadata.modified()`).
    pub modified_ms: Option<u64>,
}

/// Lists the visible entries of `path` for the file explorer.
///
/// Dot files are skipped, entries are classified and sorted (databases, then
/// directories, then PGN files, each case-insensitively by name). Failure to
/// open or iterate the directory aborts the whole listing: on a network
/// filesystem a mid-iteration I/O error usually means the whole share is
/// unusable, and silently returning a partial (or empty) listing would hide
/// that from the user.
pub fn list_directory(path: &Path) -> Result<Vec<DirectoryEntry>> {
    let display = path.display().to_string();
    match fs::metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(ChessBrowserError::PathNotFound(display));
        }
        Err(e) => {
            return Err(ChessBrowserError::ListDirectory {
                path: display,
                source: e,
            });
        }
        Ok(metadata) if !metadata.is_dir() => {
            return Err(ChessBrowserError::NotADirectory(display));
        }
        Ok(_) => {}
    }

    let read_dir = fs::read_dir(path).map_err(|e| ChessBrowserError::ListDirectory {
        path: display.clone(),
        source: e,
    })?;

    let mut entries = Vec::new();
    for entry in read_dir {
        let entry = entry.map_err(|e| ChessBrowserError::ListDirectory {
            path: display.clone(),
            source: e,
        })?;
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        let entry_path = entry.path();
        if is_directory(&entry, &entry_path) {
            let kind = if has_database_files(&entry_path) {
                DirectoryEntryKind::Database
            } else {
                DirectoryEntryKind::Directory
            };
            // ChessBase files live alongside directories — but a directory
            // itself is never a Chessbase entry. That's handled below for file
            // entries (`*.cbh`/`*.2cbh`). Keep directory classification here.
            // Plain folders: no recursive size (would scan subtrees). Databases
            // are summed via `directory_size` — their payload is the point.
            let (size_bytes, modified_ms) = match fs::metadata(&entry_path) {
                Ok(meta) => {
                    let size = if kind == DirectoryEntryKind::Database {
                        Some(directory_size(&entry_path))
                    } else {
                        None
                    };
                    let mtime = meta
                        .modified()
                        .ok()
                        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                        .map(|d| d.as_millis() as u64);
                    (size, mtime)
                }
                Err(_) => (None, None),
            };
            entries.push(DirectoryEntry {
                name,
                path: entry_path,
                kind,
                size_bytes,
                modified_ms,
            });
        } else if is_chessbase_file(&entry_path) {
            let (size_bytes, modified_ms) = match fs::metadata(&entry_path) {
                Ok(meta) => {
                    let mtime = meta
                        .modified()
                        .ok()
                        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                        .map(|d| d.as_millis() as u64);
                    // Size is the sum of every `name.*` file with a three-letter
                    // extension (folders are ignored even when their name matches).
                    let stem = entry_path.with_extension("");
                    (Some(chessbase_total_size(&stem)), mtime)
                }
                Err(_) => (Some(0), None),
            };
            entries.push(DirectoryEntry {
                name,
                path: entry_path,
                kind: DirectoryEntryKind::Chessbase,
                size_bytes,
                modified_ms,
            });
        } else if is_chessbase_auxiliary(&entry_path) {
            // Hide auxiliary ChessBase files (cbg, cbp, etc.) when they belong to a
            // database whose .cbh is present — the explorer shows the single .cbh
            // entry instead.
            continue;
        } else if name.ends_with(".pgn") {
            let (size_bytes, modified_ms) = match fs::metadata(&entry_path) {
                Ok(meta) => {
                    let mtime = meta
                        .modified()
                        .ok()
                        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                        .map(|d| d.as_millis() as u64);
                    (Some(meta.len()), mtime)
                }
                Err(_) => (Some(0), None),
            };
            entries.push(DirectoryEntry {
                name,
                path: entry_path,
                kind: DirectoryEntryKind::PgnFile,
                size_bytes,
                modified_ms,
            });
        } else if let Ok(meta) = fs::metadata(&entry_path)
            && meta.is_file()
            && is_executable(&entry_path, &meta)
        {
            // Generic regular files: only expose if executable (UCI engine
            // binaries). This preserves the main explorer's hiding of
            // non-PGN files while making engine binaries discoverable via
            // the engine picker. Dotfiles already skipped above.
            let mtime = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as u64);
            entries.push(DirectoryEntry {
                name,
                path: entry_path,
                kind: DirectoryEntryKind::Executable,
                size_bytes: Some(meta.len()),
                modified_ms: mtime,
            });
        }
    }

    entries.sort_by(|a, b| {
        let order = |kind: &DirectoryEntryKind| -> u8 {
            match kind {
                DirectoryEntryKind::Database => 0,
                DirectoryEntryKind::Chessbase => 1,
                DirectoryEntryKind::Directory => 2,
                DirectoryEntryKind::Executable => 3,
                DirectoryEntryKind::PgnFile => 4,
            }
        };
        let cmp = order(&a.kind).cmp(&order(&b.kind));
        if cmp != std::cmp::Ordering::Equal {
            return cmp;
        }
        a.name.to_lowercase().cmp(&b.name.to_lowercase())
    });

    Ok(entries)
}

fn is_executable(path: &Path, meta: &fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = path;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(windows)]
    {
        let _ = meta;
        path.extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
            || path
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| !n.contains('.'))
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (path, meta);
        false
    }
}

fn directory_size(path: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(path) else {
        return 0;
    };
    entries
        .filter_map(|r| r.ok())
        .map(|entry| {
            let p = entry.path();
            if p.is_dir() {
                directory_size(&p)
            } else {
                entry.metadata().map(|m| m.len()).unwrap_or(0)
            }
        })
        .sum()
}

fn is_chessbase_file(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    if !(ext.eq_ignore_ascii_case("cbh") || ext.eq_ignore_ascii_case("2cbh")) {
        return false;
    }
    // Require sibling *.cbg (classic) or standalone 2cbh (future). Check stem.
    let stem = path.with_extension("");
    stem.with_extension("cbg").exists()
        || (ext.eq_ignore_ascii_case("2cbh") && path.exists())
}

fn is_chessbase_auxiliary(path: &Path) -> bool {
    const AUX: &[&str] = &[
        "cba", "cbb", "cbc", "cbe", "cbg", "cbgi", "cbj", "cbm", "cbp", "cbs", "cbt", "cbtt", "cib",
        "cit", "ck1", "ck2", "ck3", "ckn", "cko", "cp1", "cp2", "cp3", "cpn", "cpo", "cbv", "cbz",
        "flags", "ini", "rb0", "rb1", "rb2", "elo", "elo2", "plh", "pmm", "2cbh",
    ];
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    if !AUX.iter().any(|a| ext.eq_ignore_ascii_case(a)) {
        return false;
    }
    // Only hide when a sibling .cbh exists — otherwise it's just a stray file.
    let stem = path.with_extension("");
    stem.with_extension("cbh").exists() || stem.with_extension("2cbh").exists()
}

/// Files that make up a ChessBase database: every file in the containing
/// directory that shares `stem`'s file name and has a three-letter extension —
/// the `.cbh` itself plus its companion files (`.cbg`, `.cbp`, `.ini`, …).
/// Directories are ignored even when their names match. Returns `(path, byte
/// size)` pairs.
pub fn chessbase_companion_files(stem: &Path) -> Vec<(PathBuf, u64)> {
    let Some(stem_name) = stem.file_name() else {
        return Vec::new();
    };
    let Some(parent) = stem.parent() else {
        return Vec::new();
    };
    let Ok(read_dir) = fs::read_dir(parent) else {
        return Vec::new();
    };
    let mut files = Vec::new();
    for entry in read_dir.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        if path.file_stem() != Some(stem_name) {
            continue;
        }
        let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
            continue;
        };
        if ext.len() != 3 {
            continue;
        }
        if let Ok(meta) = fs::metadata(&path) {
            files.push((path, meta.len()));
        }
    }
    files
}

/// Total on-disk size of a ChessBase database: the sum of every `name.*`
/// file with a three-letter extension next to `stem` (see
/// [`chessbase_companion_files`]).
pub fn chessbase_total_size(stem: &Path) -> u64 {
    chessbase_companion_files(stem)
        .iter()
        .map(|(_, size)| *size)
        .sum()
}

/// Decides whether a readdir entry is a directory, preferring the `d_type`
/// reported by the read itself (no extra syscall) and following symlinks the
/// way `Path::is_dir` does. Falls back to `stat` when the file type is
/// unknown or missing — some filesystems, notably network ones, do not
/// provide `d_type` for every entry.
fn is_directory(entry: &fs::DirEntry, entry_path: &Path) -> bool {
    match entry.file_type() {
        // The readdir already told us; no extra syscall needed.
        Ok(file_type) if file_type.is_dir() => true,
        // Symlinks follow their target, like `Path::is_dir` does.
        Ok(file_type) if file_type.is_symlink() => entry_path.is_dir(),
        // A known concrete regular file cannot be a directory.
        Ok(file_type) if file_type.is_file() => false,
        // Unknown type or unreadable dirent: stat it.
        _ => entry_path.is_dir(),
    }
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
        let root = std::env::temp_dir().join(format!("chess-browser-fs-{tag}-{suffix}"));
        fs::create_dir(&root).expect("create test directory");
        root
    }

    fn make_database_dir(parent: &Path, name: &str) -> PathBuf {
        let dir = parent.join(name);
        fs::create_dir(&dir).expect("create database directory");
        fs::write(dir.join("games.idx"), b"").expect("write games.idx");
        fs::write(dir.join("games.dat"), b"").expect("write games.dat");
        dir
    }

    #[test]
    fn missing_paths_and_plain_files_report_distinct_errors() {
        let root = temp_root("errors");

        let error = list_directory(&root.join("nope")).expect_err("missing path must fail");
        match error {
            ChessBrowserError::PathNotFound(message) => {
                assert!(message.contains("nope"), "unexpected: {message}");
            }
            other => panic!("expected PathNotFound, got {other:?}"),
        }

        let file = root.join("games.pgn");
        fs::write(&file, b"[Event \"Test\"]\n").expect("write pgn");
        let error = list_directory(&file).expect_err("file path must fail");
        match error {
            ChessBrowserError::NotADirectory(message) => {
                assert!(message.contains("games.pgn"), "unexpected: {message}");
            }
            other => panic!("expected NotADirectory, got {other:?}"),
        }

        fs::remove_dir_all(root).expect("remove test directory");
    }

    #[test]
    fn listing_classifies_sorts_and_hides_dotfiles() {
        let root = temp_root("listing");
        fs::create_dir(root.join("plain")).expect("create plain directory");
        let db_dir = make_database_dir(&root, "endgames");
        fs::write(root.join("zeta.pgn"), b"[Event \"Test\"]\n").expect("write pgn");
        fs::write(root.join(".hidden.pgn"), b"").expect("write hidden pgn");
        fs::write(root.join("notes.txt"), b"").expect("write txt");

        let entries = list_directory(&root).expect("list directory");
        let names_and_kinds: Vec<(String, DirectoryEntryKind)> = entries
            .iter()
            .map(|entry| (entry.name.clone(), entry.kind))
            .collect();
        assert_eq!(
            names_and_kinds,
            vec![
                ("endgames".to_string(), DirectoryEntryKind::Database),
                ("plain".to_string(), DirectoryEntryKind::Directory),
                ("zeta.pgn".to_string(), DirectoryEntryKind::PgnFile),
            ]
        );

        // Database size is recursive sum (empty idx/dat => 0)
        assert_eq!(entries[0].size_bytes, Some(0));
        assert!(entries[0].modified_ms.is_some());
        assert_eq!(entries[0].path, db_dir);

        let plain = &entries[1];
        assert_eq!(plain.size_bytes, None);
        assert!(plain.modified_ms.is_some());

        let pgn = &entries[2];
        assert_eq!(pgn.size_bytes, Some(15));
        assert!(pgn.modified_ms.is_some());
        assert_eq!(pgn.path, root.join("zeta.pgn"));

        fs::remove_dir_all(root).expect("remove test directory");
    }

    #[test]
    fn chessbase_size_sums_only_matching_three_letter_files() {
        let root = temp_root("chessbase-size");
        for (name, bytes) in [
            ("game.cbh", 100u64),
            ("game.cbg", 200),
            ("game.ini", 50),
            ("game.jpeg", 4000),
            ("game.cbgi", 5000),
        ] {
            fs::write(root.join(name), vec![0u8; bytes as usize]).expect("write companion");
        }
        // A directory whose name matches the stem must be ignored, even though
        // its extension is three letters — size-wise and in the listing.
        fs::create_dir(root.join("game.html")).expect("create matching folder");
        fs::write(root.join("game.html/view.html"), b"").expect("write inside folder");
        // A different stem is a separate database (needs its own cbg sibling
        // to be classified as ChessBase).
        fs::write(root.join("other.cbh"), vec![0u8; 10]).expect("write other cbh");
        fs::write(root.join("other.cbg"), vec![0u8; 5]).expect("write other cbg");

        let game_stem = root.join("game");
        let companions = chessbase_companion_files(&game_stem);
        let by_name: Vec<String> = companions
            .iter()
            .map(|(path, _)| {
                path.file_name()
                    .expect("companion has a name")
                    .to_string_lossy()
                    .to_string()
            })
            .collect();
        assert!(
            by_name.iter().all(|n| {
                matches!(
                    n.as_str(),
                    "game.cbh" | "game.cbg" | "game.ini"
                )
            }),
            "unexpected companions: {by_name:?}"
        );
        assert_eq!(chessbase_total_size(&game_stem), 350);

        let entries = list_directory(&root).expect("list directory");
        let game = entries
            .iter()
            .find(|entry| entry.name == "game.cbh")
            .expect("game cbh entry");
        assert_eq!(game.kind, DirectoryEntryKind::Chessbase);
        assert_eq!(game.size_bytes, Some(350));

        let html = entries
            .iter()
            .find(|entry| entry.name == "game.html")
            .expect("game.html directory entry");
        assert_eq!(html.kind, DirectoryEntryKind::Directory);
        assert!(
            entries.iter().all(|entry| entry.name != "game.jpeg"),
            "four-letter extension must not appear"
        );
        assert!(
            entries.iter().all(|entry| entry.name != "game.cbgi"),
            "auxiliary four-letter file must stay hidden"
        );

        let other = entries
            .iter()
            .find(|entry| entry.name == "other.cbh")
            .expect("other cbh entry");
        assert_eq!(other.size_bytes, Some(15));

        fs::remove_dir_all(root).expect("remove test directory");
    }

    #[test]
    fn symlinks_are_classified_like_their_targets() {
        let root = temp_root("symlinks");
        fs::create_dir(root.join("real")).expect("create directory");
        #[cfg(unix)]
        std::os::unix::fs::symlink(root.join("real"), root.join("link")).expect("create symlink");
        #[cfg(unix)]
        std::os::unix::fs::symlink(root.join("missing-target"), root.join("broken.pgn"))
            .expect("create broken symlink");

        let entries = list_directory(&root).expect("list directory");

        let link = entries
            .iter()
            .find(|entry| entry.name == "link")
            .expect("directory symlink entry");
        assert_eq!(link.kind, DirectoryEntryKind::Directory);

        // A broken symlink is not a directory, so a `.pgn` one degrades to a
        // plain PGN entry with size 0 (its stat fails) — same as before.
        let broken = entries
            .iter()
            .find(|entry| entry.name == "broken.pgn")
            .expect("broken .pgn symlink entry");
        assert_eq!(broken.kind, DirectoryEntryKind::PgnFile);
        assert_eq!(broken.size_bytes, Some(0));

        fs::remove_dir_all(root).expect("remove test directory");
    }
}
