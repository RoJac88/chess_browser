//! Process-wide pool of open [`PgnDatabase`]s keyed by file path.
//!
//! PGN files have no long-lived server handle: every IPC command used to
//! re-read and re-parse the entire file, making each interaction O(file
//! size). A session keeps the open database (catalog plus mmap-backed bytes)
//! alive between commands and revalidates it against the file's
//! `(mtime, len)` stamp on every checkout, so external edits are absorbed
//! exactly as they were under per-command reopens while repeat visits cost
//! nothing.
//!
//! Write safety needs no extra coordination: before splicing, `PgnDatabase`
//! compares the full current file bytes against its snapshot and refuses on
//! mismatch, so even a racing stale session cannot clobber another process's
//! changes. Bulk transfer paths (`paste.rs`) deliberately keep their own
//! per-operation opens: they are already amortized over hundreds of games.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use chess_browser_core::{ChessBrowserError, PgnDatabase, Result};

/// How many PGN files may retain an open session. Each slot holds the parsed
/// catalog; file bytes beyond the owned-copy threshold are mmap-backed and
/// evictable by the OS, so the bound mainly caps catalog memory.
const MAX_PGN_SESSIONS: usize = 4;

/// File identity used for external-change detection: mtime plus length.
#[derive(Clone, Copy, PartialEq, Eq)]
struct FileStamp {
    modified: Option<SystemTime>,
    len: u64,
}

/// `None` when the file cannot be stated at all (deleted or inaccessible),
/// which forces a checkout miss and surfaces the proper open error.
fn file_stamp(path: &str) -> Option<FileStamp> {
    let metadata = std::fs::metadata(path).ok()?;
    Some(FileStamp {
        modified: metadata.modified().ok(),
        len: metadata.len(),
    })
}

struct PgnSessionSlot {
    stamp: Option<FileStamp>,
    db: Arc<Mutex<PgnDatabase>>,
}

#[derive(Default)]
struct Inner {
    slots: HashMap<String, PgnSessionSlot>,
    /// Recency order for eviction; least recently used first.
    order: Vec<String>,
}

/// Shared, LRU-bounded pool of open PGN databases (see module docs).
///
/// Cloning is cheap: handles share one inner store, so commands can move a
/// clone into `spawn_blocking` closures.
#[derive(Clone, Default)]
pub struct PgnSessionCache {
    inner: Arc<Mutex<Inner>>,
}

fn poisoned() -> ChessBrowserError {
    ChessBrowserError::Other("Internal error: PGN session cache poisoned".into())
}

fn touch(inner: &mut Inner, path: &str) {
    if let Some(position) = inner.order.iter().position(|key| key == path) {
        inner.order.remove(position);
    }
    inner.order.push(path.to_string());
}

impl PgnSessionCache {
    pub fn new() -> Self {
        Self::default()
    }

    /// Drops every session; called when database paths disappear wholesale.
    pub fn clear(&self) {
        if let Ok(mut inner) = self.inner.lock() {
            inner.slots.clear();
            inner.order.clear();
        }
    }

    /// Drops entries for `roots` including anything nested underneath them
    /// (a moved or renamed folder changes every database path below it).
    pub fn drop_paths(&self, roots: &[String]) {
        let Ok(mut inner) = self.inner.lock() else {
            return;
        };
        let stale: Vec<String> = inner
            .slots
            .keys()
            .filter(|key| roots.iter().any(|root| is_within(key, root)))
            .cloned()
            .collect();
        for key in &stale {
            inner.slots.remove(key);
        }
        inner.order.retain(|key| !stale.contains(key));
    }

    /// Runs `op` with exclusive access to the open database for `path`,
    /// reopening first when no live session exists or the file changed
    /// externally since the last command. The stamp is refreshed afterwards
    /// so this module's own writes do not force a pointless reopen on the
    /// next command.
    pub fn with<T>(&self, path: &str, op: impl FnOnce(&mut PgnDatabase) -> Result<T>) -> Result<T> {
        let db = self.checkout(path)?;
        let result = {
            let mut guard = db.lock().map_err(|_| poisoned())?;
            op(&mut guard)
        };
        self.restamp(path);
        result
    }

    /// Updates the recorded file identity for `path` after an operation so
    /// the next checkout recognizes the post-operation file as current.
    fn restamp(&self, path: &str) {
        let Some(stamp) = file_stamp(path) else {
            return;
        };
        if let Ok(mut inner) = self.inner.lock() {
            if let Some(slot) = inner.slots.get_mut(path) {
                slot.stamp = Some(stamp);
            }
        }
    }

    /// Returns the shared database handle for `path`, opening (or reopening,
    /// after an external change) as needed. Two concurrent misses may both
    /// open the file once; the last insert wins and the loser's handle stays
    /// valid for its in-flight operation, protected by the byte-compare
    /// guard on writes.
    fn checkout(&self, path: &str) -> Result<Arc<Mutex<PgnDatabase>>> {
        let now = file_stamp(path);
        {
            let mut inner = self.inner.lock().map_err(|_| poisoned())?;
            let hit = inner.slots.get(path).and_then(|slot| {
                if now.is_some() && slot.stamp == now {
                    Some(slot.db.clone())
                } else {
                    None
                }
            });
            if let Some(db) = hit {
                touch(&mut inner, path);
                return Ok(db);
            }
        }

        // Open outside the cache lock: parsing a huge file's catalog must
        // not stall unrelated PGN commands on other paths.
        let db = PgnDatabase::open_existing(Path::new(path))?;
        let slot = PgnSessionSlot {
            stamp: file_stamp(path),
            db: Arc::new(Mutex::new(db)),
        };
        let handle = slot.db.clone();
        let mut inner = self.inner.lock().map_err(|_| poisoned())?;
        inner.slots.insert(path.to_string(), slot);
        touch(&mut inner, path);
        while inner.slots.len() > MAX_PGN_SESSIONS {
            let Some(victim) = inner.order.first() else {
                break;
            };
            let victim = victim.clone();
            inner.order.remove(0);
            // The victim can only be the freshly stored path when every
            // other entry vanished already; removing it anyway would make
            // the cache thrash, so keep it in that case.
            if victim != path {
                inner.slots.remove(&victim);
            }
        }
        Ok(handle)
    }
}

/// True when `key` is `root` itself or lives underneath it. Mirrors the
/// normalization used by the entity cache: database paths reach both caches
/// exactly as the frontend passed them.
fn is_within(key: &str, root: &str) -> bool {
    key == root || key.starts_with(&format!("{root}/")) || key.starts_with(&format!("{root}\\"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    static TEST_COUNTER: AtomicU32 = AtomicU32::new(0);

    const ONE_GAME: &str =
        "[Event \"S\"]\n[White \"A\"]\n[Black \"B\"]\n[Result \"*\"]\n\n1. e4 e5 *\n";

    fn write_pgn(content: &str) -> String {
        let dir = std::env::temp_dir().join("chess_browser_pgn_session_test");
        std::fs::create_dir_all(&dir).unwrap();
        let n = TEST_COUNTER.fetch_add(1, Ordering::SeqCst);
        let path = dir.join(format!("session_{n}.pgn"));
        std::fs::write(&path, content).unwrap();
        path.to_string_lossy().into_owned()
    }

    #[test]
    fn reuses_the_same_database_while_the_file_is_unchanged() {
        let cache = PgnSessionCache::new();
        let path = write_pgn(ONE_GAME);

        let first = cache.checkout(&path).unwrap();
        let second = cache.checkout(&path).unwrap();
        assert!(Arc::ptr_eq(&first, &second), "expected a session hit");

        // A read command through `with` also lands on the same session.
        let third = cache.checkout(&path).unwrap();
        assert!(Arc::ptr_eq(&first, &third));
    }

    #[test]
    fn reopens_when_an_external_write_changes_the_file() {
        let cache = PgnSessionCache::new();
        let path = write_pgn(ONE_GAME);
        let before = cache.checkout(&path).unwrap();

        // Different game count guarantees a different length, so the stamp
        // mismatch cannot depend on mtime resolution.
        let external = format!("{ONE_GAME}{ONE_GAME}");
        std::fs::write(&path, &external).unwrap();

        let after = cache.checkout(&path).unwrap();
        assert!(
            !Arc::ptr_eq(&before, &after),
            "stale session must be replaced"
        );
        let count = cache
            .with(&path, |db| Ok(db.game_count()))
            .map_err(|e| e.to_string())
            .unwrap();
        assert_eq!(count, 2, "reopened session must see the new content");
    }

    #[test]
    fn own_writes_do_not_force_a_reopen_on_the_next_command() {
        let cache = PgnSessionCache::new();
        let path = write_pgn(ONE_GAME);
        let before = cache.checkout(&path).unwrap();

        cache
            .with(&path, |db| {
                db.create_game(
                    "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
                    // Realistic minimum tags for a GUI-created game.
                    &chess_browser_core::GameTags {
                        white: Some("C".into()),
                        black: Some("D".into()),
                        ..Default::default()
                    },
                    &chess_browser_core::AnnotatedGame {
                        initial_comment: None,
                        initial_tags: Vec::new(),
                        moves: vec![chess_browser_core::AnnotatedMove {
                            san: "e4".into(),
                            uci: "e2e4".into(),
                            nags: vec![],
                            comment: None,
                            tags: vec![],
                            variations: vec![],
                        }],
                    },
                )
                .map(|_| ())
            })
            .unwrap();

        let after = cache.checkout(&path).unwrap();
        assert!(
            Arc::ptr_eq(&before, &after),
            "restamp must recognize the post-write file"
        );
        let count = cache.with(&path, |db| Ok(db.game_count())).unwrap();
        assert_eq!(count, 2);
    }

    #[test]
    fn missing_files_report_pgn_file_not_found() {
        let cache = PgnSessionCache::new();
        let path = std::env::temp_dir()
            .join("chess_browser_pgn_session_test")
            .join(format!(
                "missing_{}.pgn",
                TEST_COUNTER.fetch_add(1, Ordering::SeqCst)
            ));
        let err = cache
            .with(&path.to_string_lossy(), |_: &mut PgnDatabase| Ok(()))
            .unwrap_err();
        assert!(
            matches!(err, ChessBrowserError::PgnFileNotFound(_)),
            "{err}"
        );
    }

    #[test]
    fn evicts_least_recently_used_sessions() {
        let cache = PgnSessionCache::new();
        let paths: Vec<String> = (0..MAX_PGN_SESSIONS)
            .map(|i| write_pgn(&format!("{ONE_GAME}[Custom \"{i}\"]\n\n1. d4 d5 *\n")))
            .collect();
        let handles: Vec<Arc<Mutex<PgnDatabase>>> =
            paths.iter().map(|p| cache.checkout(p).unwrap()).collect();

        // Touch the oldest so the newest becomes the victim.
        let _ = cache.checkout(&paths[0]).unwrap();
        let fresh_path = write_pgn(&format!("{ONE_GAME}[Custom \"fresh\"]\n\n1. c4 *\n"));
        let _ = cache.checkout(&fresh_path).unwrap();

        assert!(Arc::ptr_eq(
            &handles[0],
            &cache.checkout(&paths[0]).unwrap()
        ));
        assert!(!Arc::ptr_eq(
            &handles[1],
            &cache.checkout(&paths[1]).unwrap()
        ));
        let inner = cache.inner.lock().unwrap();
        assert_eq!(inner.slots.len(), MAX_PGN_SESSIONS);
    }

    #[test]
    fn drop_paths_removes_subtrees() {
        let cache = PgnSessionCache::new();
        let path = write_pgn(ONE_GAME);
        let _ = cache.checkout(&path).unwrap();
        let parent = Path::new(&path)
            .parent()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        cache.drop_paths(&[parent]);
        let inner = cache.inner.lock().unwrap();
        assert!(inner.slots.is_empty());
    }
}
