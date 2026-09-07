//! Generic LRU session cache for file-backed databases (PGN, CBH).
//!
//! Unifies `pgn_session.rs` and `chessbase_sessions.rs` which were ~90% identical:
//! `FileStamp` validation, `checkout`/`with`/`restamp`/`drop_paths`, LRU via
//! `LruPathCache`. Only the *stamp source* (which file to stat) and the *open*
//! function differ per database kind, so they are parameterized via traits.

use std::marker::PhantomData;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use chess_browser_core::{ChessBrowserError, Result};

use crate::lru_cache::LruPathCache;

/// File identity used for external-change detection: mtime plus length.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct FileStamp {
    pub modified: Option<SystemTime>,
    pub len: u64,
}

/// How to open a database from a path. Implemented for `PgnDatabase` and
/// `ChessbaseDb` (and any future file-backed kind).
pub trait SessionDb: Send + 'static {
    fn open(path: &Path) -> Result<Self>
    where
        Self: Sized;
}

/// How to compute the file stamp for a path. PGN stats the file itself;
/// CBH stats the sibling `.cbh` file (see `chessbase_sessions.rs`).
pub trait StampSource: Send + Sync + 'static {
    fn stamp(path: &str) -> Option<FileStamp>;
}

struct Slot<Db> {
    stamp: Option<FileStamp>,
    db: Arc<Mutex<Db>>,
}

/// Generic LRU-bounded session pool. `Db` is the database type, `S` is the
/// stamp strategy. Cloning is cheap (shared `Arc`).
pub struct SessionCache<Db: SessionDb, S: StampSource> {
    inner: Arc<LruPathCache<Slot<Db>>>,
    _stamp: PhantomData<S>,
}

fn poisoned(kind: &str) -> ChessBrowserError {
    ChessBrowserError::Other(format!("Internal error: {kind} session cache poisoned"))
}

impl<Db: SessionDb, S: StampSource> Clone for SessionCache<Db, S> {
    fn clone(&self) -> Self {
        Self {
            inner: Arc::clone(&self.inner),
            _stamp: PhantomData,
        }
    }
}

impl<Db: SessionDb, S: StampSource> SessionCache<Db, S> {
    pub fn new(max: usize) -> Self {
        Self {
            inner: Arc::new(LruPathCache::new(max)),
            _stamp: PhantomData,
        }
    }

    /// Drops entries for `roots` including anything nested underneath them.
    pub fn drop_paths(&self, roots: &[String]) {
        self.inner.drop_paths(roots);
    }

    /// Runs `op` with exclusive access to the open database for `path`,
    /// reopening first when no live session exists or the file changed
    /// externally since the last command. The stamp is refreshed afterwards
    /// so this module's own writes do not force a pointless reopen on the
    /// next command.
    pub fn with<T>(&self, path: &str, op: impl FnOnce(&mut Db) -> Result<T>) -> Result<T> {
        let db = self.checkout(path)?;
        let result = {
            let mut guard = db.lock().map_err(|_| poisoned(std::any::type_name::<Db>()))?;
            op(&mut guard)
        };
        self.restamp(path);
        result
    }

    fn restamp(&self, path: &str) {
        let Some(stamp) = S::stamp(path) else {
            return;
        };
        if let Some(mut inner) = self.inner.lock() {
            if let Some(slot) = inner.slots.get_mut(path) {
                slot.stamp = Some(stamp);
            }
        }
    }

    fn checkout(&self, path: &str) -> Result<Arc<Mutex<Db>>> {
        let now = S::stamp(path);
        if let Some(mut inner) = self.inner.lock() {
            let hit = inner.slots.get(path).and_then(|slot| {
                if now.is_some() && slot.stamp == now {
                    Some(slot.db.clone())
                } else {
                    None
                }
            });
            if let Some(db) = hit {
                inner.touch(path);
                return Ok(db);
            }
        }

        // Open outside the cache lock: parsing a huge file must not stall
        // unrelated commands on other paths.
        let db = Db::open(Path::new(path))?;
        let slot = Slot {
            stamp: S::stamp(path),
            db: Arc::new(Mutex::new(db)),
        };
        let handle = slot.db.clone();
        self.inner.insert_fresh(path, slot);
        Ok(handle)
    }
}

// ---------------------------------------------------------------------------
// Stamp sources

/// PGN stamps the file itself (length + mtime).
pub struct PgnStamp;

impl StampSource for PgnStamp {
    fn stamp(path: &str) -> Option<FileStamp> {
        let meta = std::fs::metadata(path).ok()?;
        Some(FileStamp {
            modified: meta.modified().ok(),
            len: meta.len(),
        })
    }
}

/// CBH stamps the sibling `.cbh` (or `.2cbh`) file length + mtime.
/// Mirrors `chessbase_sessions::file_stamp`.
pub struct CbhStamp;

impl StampSource for CbhStamp {
    fn stamp(path: &str) -> Option<FileStamp> {
        // ChessBase files are addressed by their `.cbh` (or `.2cbh`) path; stamp
        // that file directly. The previous branches converged (both `to_path_buf`)
        // so collapse them — the probe still goes through `ChessbaseDb::open`.
        let meta = std::fs::metadata(Path::new(path)).ok()?;
        Some(FileStamp {
            modified: meta.modified().ok(),
            len: meta.len(),
        })
    }
}

// ---------------------------------------------------------------------------
// SessionDb impls (foreign trait for foreign type — allowed because trait is local).

impl SessionDb for chess_browser_core::PgnDatabase {
    fn open(path: &Path) -> Result<Self> {
        Self::open_existing(path)
    }
}

impl SessionDb for chess_browser_core::ChessbaseDb {
    fn open(path: &Path) -> Result<Self> {
        Self::open(path)
    }
}

// Convenience type aliases (also exported via `pgn_session`/`chessbase_sessions` shims).

pub type PgnSessionCache = SessionCache<chess_browser_core::PgnDatabase, PgnStamp>;
pub type ChessbaseSessionCache = SessionCache<chess_browser_core::ChessbaseDb, CbhStamp>;

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    const ONE_GAME: &str =
        "[Event \"S\"]\n[White \"A\"]\n[Black \"B\"]\n[Result \"*\"]\n\n1. e4 e5 *\n";

    static TEST_COUNTER: AtomicU32 = AtomicU32::new(0);

    fn write_pgn(content: &str) -> String {
        let dir = std::env::temp_dir().join("chess_browser_session_cache_test");
        std::fs::create_dir_all(&dir).unwrap();
        let n = TEST_COUNTER.fetch_add(1, Ordering::SeqCst);
        let path = dir.join(format!("session_{n}.pgn"));
        std::fs::write(&path, content).unwrap();
        path.to_string_lossy().into_owned()
    }

    #[test]
    fn reuses_the_same_database_while_the_file_is_unchanged() {
        let cache = PgnSessionCache::new(4);
        let path = write_pgn(ONE_GAME);

        let first = cache.checkout(&path).unwrap();
        let second = cache.checkout(&path).unwrap();
        assert!(Arc::ptr_eq(&first, &second), "expected a session hit");
        let third = cache.checkout(&path).unwrap();
        assert!(Arc::ptr_eq(&first, &third));
    }

    #[test]
    fn reopens_when_an_external_write_changes_the_file() {
        let cache = PgnSessionCache::new(4);
        let path = write_pgn(ONE_GAME);
        let before = cache.checkout(&path).unwrap();
        let external = format!("{ONE_GAME}{ONE_GAME}");
        std::fs::write(&path, &external).unwrap();
        let after = cache.checkout(&path).unwrap();
        assert!(!Arc::ptr_eq(&before, &after), "stale session must be replaced");
        let count = cache
            .with(&path, |db| Ok(db.game_count()))
            .map_err(|e| e.to_string())
            .unwrap();
        assert_eq!(count, 2, "reopened session must see the new content");
    }

    #[test]
    fn own_writes_do_not_force_a_reopen_on_the_next_command() {
        let cache = PgnSessionCache::new(4);
        let path = write_pgn(ONE_GAME);
        let before = cache.checkout(&path).unwrap();

        cache
            .with(&path, |db| {
                db.create_game(
                    "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
                    &chess_browser_core::GameTags {
                        white: Some("C".into()),
                        black: Some("D".into()),
                        ..Default::default()
                    },
                    &[],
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
}
