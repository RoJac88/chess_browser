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
    /// Any other directory.
    Directory,
    /// A `.pgn` file.
    PgnFile,
}

/// One entry of a directory listing.
#[derive(Debug, Clone)]
pub struct DirectoryEntry {
    /// Raw (lossily decoded) file name, without display transformations.
    pub name: String,
    /// Full path of the entry.
    pub path: PathBuf,
    pub kind: DirectoryEntryKind,
    /// File size for `.pgn` entries; `None` for directories (recursive sizes
    /// would make every listing scan entire subtrees).
    pub size_bytes: Option<u64>,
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
            entries.push(DirectoryEntry {
                name,
                path: entry_path,
                kind,
                size_bytes: None,
            });
        } else if name.ends_with(".pgn") {
            let size_bytes = fs::metadata(&entry_path)
                .map(|metadata| metadata.len())
                .unwrap_or(0);
            entries.push(DirectoryEntry {
                name,
                path: entry_path,
                kind: DirectoryEntryKind::PgnFile,
                size_bytes: Some(size_bytes),
            });
        }
    }

    entries.sort_by(|a, b| {
        let order = |kind: &DirectoryEntryKind| -> u8 {
            match kind {
                DirectoryEntryKind::Database => 0,
                DirectoryEntryKind::Directory => 1,
                DirectoryEntryKind::PgnFile => 2,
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

        assert_eq!(entries[0].size_bytes, None);
        assert_eq!(entries[0].path, db_dir);

        let pgn = &entries[2];
        assert_eq!(pgn.size_bytes, Some(15));
        assert_eq!(pgn.path, root.join("zeta.pgn"));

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
