//! Session cache for Classic CBH — mirrors `pgn_session.rs`.
//! Keeps `ClassicDb` (mmap + Vec<CbhEntry>) alive between commands so
//! 4.4M Mega Database does not re-read 205MB CBH per page.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use chess_browser_core::{ChessbaseDb, Result};

use crate::lru_cache::LruPathCache;

const MAX_CHESSBASE_SESSIONS: usize = 4;

#[derive(Clone, Copy, PartialEq, Eq)]
struct FileStamp {
    modified: Option<SystemTime>,
    len: u64,
}

fn file_stamp(path: &str) -> Option<FileStamp> {
    let p = Path::new(path);
    // ChessBase is file-based: use the .cbh file's stamp (the index).
    // If path is already a .cbh, use it; else try to resolve stem.
    let cbh_path = if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("cbh") || e.eq_ignore_ascii_case("2cbh")) {
        p.to_path_buf()
    } else {
        // Check if path itself is a .cbh file path; fallback to metadata of given path
        p.to_path_buf()
    };
    let meta = std::fs::metadata(&cbh_path).ok()?;
    Some(FileStamp {
        modified: meta.modified().ok(),
        len: meta.len(),
    })
}

struct ChessbaseSessionSlot {
    stamp: Option<FileStamp>,
    db: Arc<Mutex<ChessbaseDb>>,
}

#[derive(Clone)]
pub struct ChessbaseSessionCache {
    inner: Arc<LruPathCache<ChessbaseSessionSlot>>,
}

impl ChessbaseSessionCache {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(LruPathCache::new(MAX_CHESSBASE_SESSIONS)),
        }
    }

    pub fn drop_paths(&self, roots: &[String]) {
        self.inner.drop_paths(roots);
    }

    pub fn with<T>(&self, path: &str, op: impl FnOnce(&mut ChessbaseDb) -> Result<T>) -> Result<T> {
        let db = self.checkout(path)?;
        let result = {
            let mut guard = db.lock().map_err(|_| chess_browser_core::ChessBrowserError::Other("Internal error: chessbase session cache poisoned".into()))?;
            op(&mut guard)
        };
        self.restamp(path);
        result
    }

    fn restamp(&self, path: &str) {
        let Some(stamp) = file_stamp(path) else { return };
        if let Some(mut inner) = self.inner.lock() {
            if let Some(slot) = inner.slots.get_mut(path) {
                slot.stamp = Some(stamp);
            }
        }
    }

    fn checkout(&self, path: &str) -> Result<Arc<Mutex<ChessbaseDb>>> {
        let now = file_stamp(path);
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

        // Open outside lock
        let db = ChessbaseDb::open(Path::new(path))?;
        let slot = ChessbaseSessionSlot {
            stamp: file_stamp(path),
            db: Arc::new(Mutex::new(db)),
        };
        let handle = slot.db.clone();
        self.inner.insert_fresh(path, slot);
        Ok(handle)
    }
}
