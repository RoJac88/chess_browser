//! Test-only helpers shared by the crate's `#[cfg(test)]` modules.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

/// Returns a unique, not-yet-existing database directory under the system
/// temp dir, so concurrently running tests never share state.
pub(crate) fn temp_db() -> PathBuf {
    static COUNTER: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join("chess_browser_db_test");
    std::fs::create_dir_all(&dir).unwrap();
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    let path = dir.join(format!("db_{n}"));
    let _ = std::fs::remove_dir_all(&path);
    path
}
