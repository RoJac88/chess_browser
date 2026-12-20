//! Cross-process database access policy.
//!
//! A CBDB directory is guarded by a single `db.lock` file using `fs2`
//! advisory locks (POSIX `flock`, `LockFileEx` on Windows):
//!
//! * **readers** take a shared lock for the lifetime of their [`Database`]
//!   — any number of readers may browse concurrently;
//! * **writers** (import, edits, deletion, purge, reindex, migration) take
//!   an exclusive lock so at most one writer exists per database.
//!
//! The kernel releases locks when a process dies, so a crashed writer never
//! leaves a stale lock behind. Mutating methods additionally assert writer
//! mode via [`DbLock::ensure_exclusive`], turning an accidental
//! reader-mode misuse into a clear error instead of silent corruption.

use std::fs::{File, OpenOptions};
use std::path::Path;

use fs2::FileExt;

use crate::Result;

pub(crate) struct DbLock {
    file: File,
    exclusive: bool,
}

impl DbLock {
    /// Acquires the database lock, blocking until it is available. The lock
    /// file is created on demand; holding it requires only write access to
    /// the database directory.
    pub fn acquire(db_path: &Path, exclusive: bool) -> Result<Self> {
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(db_path.join("db.lock"))?;
        if exclusive {
            file.lock_exclusive()?;
        } else {
            file.lock_shared()?;
        }
        Ok(Self { file, exclusive })
    }

    /// Takes the exclusive lock without waiting: fails with
    /// [`crate::ChessBrowserError::DatabaseAccess`] while any other handle,
    /// reader or writer, has the database open.
    pub fn try_acquire_exclusive(db_path: &Path) -> Result<Self> {
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(db_path.join("db.lock"))?;
        if file.try_lock_exclusive().is_err() {
            return Err(crate::ChessBrowserError::DatabaseAccess(format!(
                "{} is open elsewhere; close it and try again",
                db_path.display()
            )));
        }
        Ok(Self {
            file,
            exclusive: true,
        })
    }

    pub fn is_exclusive(&self) -> bool {
        self.exclusive
    }

    /// Standard error for mutating operations attempted through a
    /// reader-locked handle.
    pub(crate) fn read_only_error() -> crate::ChessBrowserError {
        crate::ChessBrowserError::Other(
            "database was opened read-only; reopen it with \
             Database::open_writer to make changes"
                .into(),
        )
    }
}

impl Drop for DbLock {
    fn drop(&mut self) {
        // Best effort: the OS releases the lock when the file closes.
        drop(fs2::FileExt::unlock(&self.file));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exclusive_and_shared_locks_conflict_across_handles() {
        let dir = std::env::temp_dir().join(format!("cbdb_lock_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();

        let writer = DbLock::acquire(&dir, true).unwrap();
        assert!(writer.is_exclusive());

        // A second handle cannot take either lock kind while the writer holds it.
        let probe = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(dir.join("db.lock"))
            .unwrap();
        use fs2::FileExt;
        assert!(probe.try_lock_exclusive().is_err());
        assert!(probe.try_lock_shared().is_err());
        drop(probe);
        drop(writer);

        // After release both become available again.
        let reader = DbLock::acquire(&dir, false).unwrap();
        let probe = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(dir.join("db.lock"))
            .unwrap();
        assert!(probe.try_lock_shared().is_ok());
        assert!(probe.try_lock_exclusive().is_err());
        let _ = fs2::FileExt::unlock(&probe);
        drop(reader);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
