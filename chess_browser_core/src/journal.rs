//! Write-ahead intent journal spanning SQLite and the binary files.
//!
//! Every mutating database operation records its intent in `ops.journal`
//! (JSON lines) *before* touching binaries, and appends a `commit` entry
//! only after every component — including the SQLite transaction — is
//! durable. A crash therefore leaves one of two recoverable states:
//!
//! * **no commit entry**: [`recover_if_needed`] inspects which phases
//!   completed and either undoes (truncate appends back to their recorded
//!   lengths, delete orphan temps) or redoes (complete renames from
//!   deterministic temp names, replay SQLite writes from the journaled
//!   payload). The SQLite side is adjudicated by a sentinel row written
//!   inside the operation's own transaction (see
//!   `MetadataDb::record_txn`), never by trusting the journal alone.
//!
//! * **commit entry present**: the operation finished; the journal file is
//!   simply removed.
//!
//! Recovery runs before any open proceeds. It needs the exclusive lock, so
//! it is performed under a temporary exclusive acquisition regardless of
//! the mode the caller ultimately requested.

use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::{ChessBrowserError, Result};

/// Journal file name inside the database directory.
pub(crate) const JOURNAL_FILE: &str = "ops.journal";

/// One JSON line of the journal.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Entry {
    pub txn: u64,
    pub op: String,
    /// `begin`, then op-specific phase names in order, then `commit`.
    pub phase: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<serde_json::Value>,
}

pub(crate) struct Journal;

impl Journal {
    pub(crate) fn path(db_path: &Path) -> PathBuf {
        db_path.join(JOURNAL_FILE)
    }

    /// Parses all entries; a torn trailing line (crash during append) is
    /// tolerated and ignored.
    pub(crate) fn read(db_path: &Path) -> Result<Vec<Entry>> {
        let path = Self::path(db_path);
        if !path.exists() {
            return Ok(Vec::new());
        }
        let file = BufReader::new(File::open(&path)?);
        let mut entries = Vec::new();
        for line in file.lines() {
            let line = line?;
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            match serde_json::from_str::<Entry>(trimmed) {
                Ok(entry) => entries.push(entry),
                Err(_) => break, // torn tail: stop here
            }
        }
        Ok(entries)
    }

    /// The active transaction, if the last entry is not a commit.
    pub(crate) fn active_txn(db_path: &Path) -> Result<Option<Entry>> {
        let entries = Self::read(db_path)?;
        Ok(match entries.last() {
            Some(last) if last.phase != "commit" => Some(last.clone()),
            _ => None,
        })
    }

    /// Starts a new transaction, replacing any stale journal content (only
    /// possible after recovery, which runs under the exclusive lock).
    pub(crate) fn begin(db_path: &Path, id: u64, op: &str, data: serde_json::Value) -> Result<()> {
        let mut file = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(Self::path(db_path))?;
        Self::write_entry(
            &mut file,
            &Entry {
                txn: id,
                op: op.to_string(),
                phase: "begin".into(),
                data: Some(data),
            },
        )?;
        Ok(())
    }

    pub(crate) fn record(
        db_path: &Path,
        id: u64,
        op: &str,
        phase: &str,
        data: Option<serde_json::Value>,
    ) -> Result<()> {
        let mut file = OpenOptions::new().append(true).open(Self::path(db_path))?;
        Self::write_entry(
            &mut file,
            &Entry {
                txn: id,
                op: op.to_string(),
                phase: phase.into(),
                data,
            },
        )?;
        Ok(())
    }

    pub(crate) fn commit(db_path: &Path, id: u64, op: &str) -> Result<()> {
        Self::record(db_path, id, op, "commit", None)?;
        // The journal's whole purpose ends at commit; removing it keeps the
        // common path free of recovery work on the next open.
        let _ = std::fs::remove_file(Self::path(db_path));
        Ok(())
    }

    /// True when the transaction with `id` committed durably on the SQLite
    /// side (sentinel row visible outside any transaction).
    pub(crate) fn sqlite_committed(
        _db_path: &Path,
        id: u64,
        metadata: &crate::metadata_db::MetadataDb,
    ) -> Result<bool> {
        Ok(metadata.last_committed_txn()? >= id)
    }

    fn write_entry(file: &mut File, entry: &Entry) -> Result<()> {
        let mut line = serde_json::to_string(entry)?;
        line.push('\n');
        file.write_all(line.as_bytes())?;
        file.sync_data()?;
        Ok(())
    }
}

/// Payload of the transaction's `begin` entry.
pub(crate) fn begin_data(db_path: &Path, txn_id: u64) -> Option<serde_json::Value> {
    phase_data(db_path, txn_id, "begin")
}

/// Runs `body` inside a journaled transaction: appends the `begin`
/// entry, executes `body`, and — only when it returns `Ok` — appends the
/// `commit` entry and removes the journal file. An `Err` leaves the
/// journal active so [`recover_if_needed`] adjudicates it at the next
/// open, exactly like a crash. This centralizes the ordering contract every
/// mutating operation must follow (see the module docs).
pub(crate) fn scoped<T>(
    db_path: PathBuf,
    txn: u64,
    op: &str,
    data: serde_json::Value,
    body: impl FnOnce(u64) -> Result<T>,
) -> Result<T> {
    Journal::begin(&db_path, txn, op, data)?;
    let outcome = body(txn);
    if outcome.is_ok() {
        Journal::commit(&db_path, txn, op)?;
    }
    outcome
}

/// Latest recorded payload for `phase` inside the transaction's entries.
pub(crate) fn phase_data(db_path: &Path, txn_id: u64, phase: &str) -> Option<serde_json::Value> {
    Journal::read(db_path)
        .ok()?
        .into_iter()
        .rev()
        .filter(|e| e.txn == txn_id && e.phase == phase)
        .find_map(|e| e.data)
}

/// Monotonic transaction-id source anchored in the metadata database so ids
/// survive across processes. `next_txn_id` reserves `(max, +inf)` ranges;
/// correctness only needs uniqueness per journal lifetime.
pub(crate) fn next_txn_id(metadata: &crate::metadata_db::MetadataDb) -> Result<u64> {
    metadata.last_committed_txn().map(|n| n + 1)
}

/// Removes leftover temp files from interrupted operations whose names are
/// deterministic across reruns.
pub(crate) fn remove_operation_temps(db_path: &Path) {
    for name in [
        "games.dat.tmp",
        "games.idx.tmp",
        "games.mig.dat.tmp",
        "games.mig.idx.tmp",
    ] {
        let _ = std::fs::remove_file(db_path.join(name));
    }
}

/// Truncates the games pair back to recorded lengths (ingest undo).
fn truncate_games_pair(db_path: &Path, dat_len: u64, idx_len: u64) -> Result<()> {
    for (path, len) in [
        (db_path.join("games.dat"), dat_len),
        (db_path.join("games.idx"), idx_len),
    ] {
        let file = OpenOptions::new().write(true).open(&path)?;
        file.set_len(len)?;
        file.sync_data()?;
    }
    Ok(())
}

/// Executes recovery for an active (uncommitted) transaction. Called with
/// the exclusive lock held and before components are opened.
///
/// Per-op contracts (see each `recover_*` helper):
/// * `ingest`: binaries-first ordering makes undo a truncation; once SQLite
///   committed, missing index segments degrade to a dirty marker.
/// * `edit`: rename pairs are completed from deterministic temps or detected
///   as already applied via journaled lengths; SQLite writes are replayed
///   from the journaled payload when the sentinel says they never landed.
/// * `purge`: same skeleton as `edit`, with the remap captured in the
///   journal so the SQLite side can be replayed exactly.
pub(crate) fn recover_if_needed(db_path: &Path) -> Result<()> {
    let Some(entry) = Journal::active_txn(db_path)? else {
        return Ok(());
    };

    match entry.op.as_str() {
        "ingest" => recover_ingest(db_path, &entry),
        "edit" => recover_edit(db_path, &entry),
        "purge" => recover_purge(db_path, &entry),
        other => {
            // Unknown op from a newer build: leave everything untouched and
            // surface a clear error rather than guessing.
            Err(ChessBrowserError::Other(format!(
                "journal holds an unknown operation '{other}' written by a \
                 different build; remove {JOURNAL_FILE} manually if this \
                 database is no longer used by that build"
            )))
        }
    }
}

fn recover_ingest(db_path: &Path, entry: &Entry) -> Result<()> {
    let begin = begin_data(db_path, entry.txn).unwrap_or(serde_json::Value::Null);
    let dat_len = begin["dat_len"].as_u64().unwrap_or(0);
    let idx_len = begin["idx_len"].as_u64().unwrap_or(0);

    let metadata = crate::metadata_db::MetadataDb::open_existing(db_path)?;
    if Journal::sqlite_committed(db_path, entry.txn, &metadata)? {
        // Binaries were fsynced before SQLite committed; whatever index
        // segments are missing make the indexes stale, which self-heals.
        crate::Database::write_index_dirty_marker(
            db_path,
            crate::position_index::IndexKind::Exact,
        )?;
        crate::Database::write_index_dirty_marker(db_path, crate::position_index::IndexKind::Mask)?;
    } else {
        truncate_games_pair(db_path, dat_len, idx_len)?;
        remove_operation_temps(db_path);
        // The checkpoint's claims outrun the truncated files; drop them so
        // the next write rebuilds the checkpoint from scratch.
        crate::games_checkpoint::remove(db_path);
    }
    std::fs::remove_file(Journal::path(db_path)).ok();
    Ok(())
}

fn recover_purge(db_path: &Path, entry: &Entry) -> Result<()> {
    let binaries = phase_data(db_path, entry.txn, "binaries").unwrap_or(serde_json::Value::Null);
    let new_dat_len = binaries["new_dat_len"].as_u64();
    let new_idx_len = binaries["new_idx_len"].as_u64();

    let dat_len = std::fs::metadata(db_path.join("games.dat"))?.len();
    let idx_len = std::fs::metadata(db_path.join("games.idx"))?.len();

    let binaries_swapped = matches!((new_dat_len, new_idx_len),
        (Some(d), Some(i)) if d == dat_len && i == idx_len);

    let mut metadata = crate::metadata_db::MetadataDb::open_existing(db_path)?;
    let sqlite_done = Journal::sqlite_committed(db_path, entry.txn, &metadata)?;

    if !binaries_swapped && !sqlite_done {
        // Nothing observable happened; drop leftovers and the journal.
        remove_operation_temps(db_path);
    } else {
        // Game ids were renumbered, so both indexes are stale regardless.
        crate::Database::write_index_dirty_marker(
            db_path,
            crate::position_index::IndexKind::Exact,
        )?;
        crate::Database::write_index_dirty_marker(db_path, crate::position_index::IndexKind::Mask)?;
        // The pair was rewritten underneath the checkpoint; its claims no
        // longer describe the live files.
        crate::games_checkpoint::remove(db_path);

        if binaries_swapped && !sqlite_done {
            // Replay the metadata purge exactly, using the journaled remap.
            let remap_value = phase_data(db_path, entry.txn, "remap").ok_or_else(|| {
                ChessBrowserError::DatabaseCorrupt("purge journal lacks its remap payload".into())
            })?;
            let map: std::collections::HashMap<u32, u32> = serde_json::from_value(remap_value)
                .map_err(|e| {
                    ChessBrowserError::DatabaseCorrupt(format!(
                        "purge journal has an unreadable remap: {e}"
                    ))
                })?;
            metadata.purge(&map, Some(entry.txn))?;
            let tx = metadata.begin_transaction()?;
            metadata.record_txn(entry.txn, "purge")?;
            tx.commit()?;
        }
    }
    std::fs::remove_file(Journal::path(db_path)).ok();
    Ok(())
}

fn recover_edit(db_path: &Path, entry: &Entry) -> Result<()> {
    let begin_data = begin_data(db_path, entry.txn).unwrap_or(serde_json::Value::Null);
    let binaries = phase_data(db_path, entry.txn, "binaries").unwrap_or(serde_json::Value::Null);
    let new_dat_len = binaries["new_dat_len"].as_u64();
    let new_idx_len = binaries["new_idx_len"].as_u64();

    let dat_path = db_path.join("games.dat");
    let idx_path = db_path.join("games.idx");
    let dat_tmp = db_path.join("games.dat.tmp");
    let idx_tmp = db_path.join("games.idx.tmp");

    let dat_len = std::fs::metadata(&dat_path)?.len();
    let idx_len = std::fs::metadata(&idx_path)?.len();

    let binaries_swapped = matches!((new_dat_len, new_idx_len),
        (Some(d), Some(i)) if d == dat_len && i == idx_len);

    if binaries_swapped || tmps_complete(&dat_tmp, new_dat_len, &idx_tmp, new_idx_len) {
        // Complete any pending renames so both sides agree.
        if dat_tmp.exists() && new_dat_len == Some(std::fs::metadata(&dat_tmp)?.len()) {
            std::fs::rename(&dat_tmp, &dat_path)?;
        }
        if idx_tmp.exists() && new_idx_len == Some(std::fs::metadata(&idx_tmp)?.len()) {
            std::fs::rename(&idx_tmp, &idx_path)?;
        }
        crate::Database::write_index_dirty_marker(
            db_path,
            crate::position_index::IndexKind::Exact,
        )?;
        crate::Database::write_index_dirty_marker(db_path, crate::position_index::IndexKind::Mask)?;
        // The binaries were replaced (or just were): stale checkpoint
        // claims are dropped and rebuilt by the next write.
        crate::games_checkpoint::remove(db_path);

        // Replay the SQLite side when the sentinel says it never landed.
        let metadata = crate::metadata_db::MetadataDb::open_existing(db_path)?;
        if !Journal::sqlite_committed(db_path, entry.txn, &metadata)? {
            let game_id = begin_data["game_id"].as_u64().unwrap_or(u64::MAX);
            let moves_count = begin_data["moves_count"].as_i64().unwrap_or(0);
            let tags_value = begin_data.get("tags").cloned().unwrap_or_default();
            let tags: crate::types::GameTags = serde_json::from_value(tags_value).map_err(|e| {
                ChessBrowserError::DatabaseCorrupt(format!(
                    "journaled edit payload has unreadable tags: {e}"
                ))
            })?;
            let annotations_value = begin_data.get("annotations").cloned().unwrap_or_default();
            let annotations: Option<crate::annotation::AnnotatedGame> =
                serde_json::from_value(annotations_value).map_err(|e| {
                    ChessBrowserError::DatabaseCorrupt(format!(
                        "journaled edit payload has unreadable annotations: {e}"
                    ))
                })?;

            let tx = metadata.begin_transaction()?;
            let game_id_u32 = game_id as u32;
            metadata.update_tags(game_id_u32, &tags, moves_count as u16)?;
            // Best-effort repair of the v5 book columns from the stored game;
            // failures are harmless (the backfill task repairs them later).
            if let Ok(storage) = crate::storage::Storage::open_existing(db_path)
                && let Ok(Some(game)) =
                    storage.read_game(crate::types::CbdbGameId(game_id_u32))
            {
                    let first = game.moves.first().map(|s| s.as_str());
                    let (is_standard, _) =
                        crate::metadata_db::book_start_for_game(&game.initial_fen, first);
                    let stored = if is_standard { first } else { None };
                    let _ = metadata.update_book_start_batch(&[(game_id_u32, is_standard, stored)]);
            }
            match annotations {
                Some(a) if !a.is_empty() => {
                    metadata.write_annotations(game_id_u32, &a)?;
                }
                _ => metadata.delete_annotations(game_id_u32)?,
            }
            metadata.record_txn(entry.txn, "edit")?;
            tx.commit()?;
        }
    } else {
        // Binaries untouched: pure undo.
        remove_operation_temps(db_path);
    }
    std::fs::remove_file(Journal::path(db_path)).ok();
    Ok(())
}

fn tmps_complete(
    dat_tmp: &Path,
    dat_len: Option<u64>,
    idx_tmp: &Path,
    idx_len: Option<u64>,
) -> bool {
    let size_ok = |path: &Path, expected: Option<u64>| match expected {
        None => false,
        Some(len) => std::fs::metadata(path)
            .map(|m| m.len() == len)
            .unwrap_or(false),
    };
    size_ok(dat_tmp, dat_len) && size_ok(idx_tmp, idx_len)
}
