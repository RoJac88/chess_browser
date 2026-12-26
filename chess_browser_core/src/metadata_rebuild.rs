//! Rebuilds `metadata.db` into a fresh schema-v7 file.
//!
//! Schema v7 changes how two payloads are encoded (see
//! [`crate::metadata_codec`]), which rewrites millions of rows. Doing that in
//! place would leave the old pages behind and grow the WAL to the size of the
//! database, so the migration copies every table into `metadata.db.tmp`,
//! converting custom tags and annotations on the way, builds the indexes,
//! and renames the copy over the original. The new file has no free pages.
//!
//! Crash safety: until the final rename the original file is untouched (its
//! WAL is checkpointed into it first), and a leftover temp file is deleted by
//! the next run. The caller must hold the exclusive database lock, so no
//! other connection can have the file open while it is replaced.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use rusqlite::functions::FunctionFlags;
use rusqlite::types::{Value, ValueRef};
use rusqlite::{Connection, OpenFlags, params};

use crate::metadata_codec;
use crate::metadata_db::{METADATA_SCHEMA_VERSION, MetadataDb, REBUILT_SCHEMA_VERSION};
use crate::{ChessBrowserError, OperationProgress, Result};

/// Game ids copied per statement: the unit of progress and cancellation.
const CHUNK_IDS: i64 = 100_000;

/// What [`rebuild`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct RebuildReport {
    pub bytes_before: u64,
    pub bytes_after: u64,
}

/// Whether `metadata.db` predates schema v7 and needs [`rebuild`]. Reads the
/// version only.
pub(crate) fn needs_rebuild(db_path: &Path) -> Result<bool> {
    let conn = Connection::open_with_flags(
        db_path.join("metadata.db"),
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    conn.busy_timeout(std::time::Duration::from_secs(5))?;
    Ok(MetadataDb::schema_version(&conn)? < REBUILT_SCHEMA_VERSION)
}

fn sidecars(path: &Path) -> [PathBuf; 3] {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    ["-wal", "-shm", "-journal"].map(|suffix| path.with_file_name(format!("{name}{suffix}")))
}

fn remove_if_exists(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.into()),
    }
}

fn remove_with_sidecars(path: &Path) -> Result<()> {
    remove_if_exists(path)?;
    for sidecar in sidecars(path) {
        remove_if_exists(&sidecar)?;
    }
    Ok(())
}

fn cancelled_error() -> ChessBrowserError {
    ChessBrowserError::Other("Migration cancelled".into())
}

/// Rebuilds `metadata.db` into a fresh v7 file. The caller holds the
/// exclusive database lock.
pub(crate) fn rebuild(
    db_path: &Path,
    cancel: Option<&AtomicBool>,
    progress: &mut Option<&mut dyn FnMut(OperationProgress)>,
) -> Result<RebuildReport> {
    let path = db_path.join("metadata.db");
    let tmp = db_path.join("metadata.db.tmp");
    remove_with_sidecars(&tmp)?;

    // Bring the source up to the newest additive schema, so every column
    // the copy names exists, and fold its WAL into the main file.
    drop(MetadataDb::open_existing(db_path)?);
    {
        let src = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        src.busy_timeout(std::time::Duration::from_secs(5))?;
        let busy: i64 = src.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| row.get(0))?;
        if busy != 0 {
            return Err(ChessBrowserError::DatabaseAccess(format!(
                "{} is in use by another process",
                path.display()
            )));
        }
    }
    let bytes_before = fs::metadata(&path)?.len();

    let result = build_copy(&path, &tmp, cancel, progress);
    if let Err(e) = result {
        drop(remove_with_sidecars(&tmp));
        return Err(e);
    }

    // The old WAL must be empty before the swap: a WAL left beside the new
    // file would be replayed into it.
    let [wal, shm, _] = sidecars(&path);
    if fs::metadata(&wal).is_ok_and(|m| m.len() > 0) {
        drop(remove_with_sidecars(&tmp));
        return Err(ChessBrowserError::DatabaseAccess(format!(
            "{} was written to during the rebuild",
            path.display()
        )));
    }
    remove_if_exists(&wal)?;
    remove_if_exists(&shm)?;
    fs::rename(&tmp, &path)?;
    sync_dir(db_path);

    Ok(RebuildReport {
        bytes_before,
        bytes_after: fs::metadata(&path)?.len(),
    })
}

/// Best-effort directory fsync so the rename is durable.
fn sync_dir(dir: &Path) {
    #[cfg(unix)]
    if let Ok(handle) = fs::File::open(dir) {
        drop(handle.sync_all());
    }
    #[cfg(not(unix))]
    let _ = dir;
}

fn build_copy(
    src_path: &Path,
    tmp: &Path,
    cancel: Option<&AtomicBool>,
    progress: &mut Option<&mut dyn FnMut(OperationProgress)>,
) -> Result<()> {
    let cancelled = || cancel.is_some_and(|flag| flag.load(Ordering::Relaxed));
    let dst = Connection::open(tmp)?;
    // A scratch file until the rename: no rollback journal, no fsync per
    // statement. The finished file is synced once below.
    dst.execute_batch("PRAGMA journal_mode = OFF; PRAGMA synchronous = OFF;")?;
    MetadataDb::create_schema(&dst)?;
    // `create_schema` seeds settings for an empty database; the source's
    // own settings replace them.
    dst.execute_batch("DELETE FROM db_settings;")?;
    register_functions(&dst)?;
    dst.execute(
        "ATTACH DATABASE ?1 AS old",
        params![src_path.to_string_lossy()],
    )?;

    let max_id: Option<i64> =
        dst.query_row("SELECT MAX(game_id) FROM old.metadata", [], |row| {
            row.get(0)
        })?;
    let total = max_id.map_or(0, |id| id + 1);
    let report = |progress: &mut Option<&mut dyn FnMut(OperationProgress)>, done: i64| {
        if let Some(progress) = progress.as_deref_mut() {
            progress(
                OperationProgress::new("metadata", "Compacting game metadata")
                    .with_counts(done as u64, Some(total as u64)),
            );
        }
    };
    report(progress, 0);

    let metadata_columns = shared_columns(&dst, "metadata")?;
    let select_list = metadata_columns
        .iter()
        .map(|column| match column.as_str() {
            "custom_tags" => "cbdb_compact_tags(custom_tags)".to_string(),
            other => other.to_string(),
        })
        .collect::<Vec<_>>()
        .join(", ");
    let copy_metadata = format!(
        "INSERT INTO main.metadata ({}) SELECT {select_list} FROM old.metadata \
         WHERE game_id >= ?1 AND game_id < ?2",
        metadata_columns.join(", ")
    );
    let copy_annotations = "INSERT INTO main.annotations (game_id, tree) \
         SELECT game_id, cbdb_compress_annotations(tree) FROM old.annotations \
         WHERE game_id >= ?1 AND game_id < ?2";

    dst.execute_batch("BEGIN")?;
    let mut start = 0i64;
    while start < total {
        if cancelled() {
            return Err(cancelled_error());
        }
        let end = start.saturating_add(CHUNK_IDS);
        dst.execute(&copy_metadata, params![start, end])?;
        dst.execute(copy_annotations, params![start, end])?;
        start = end;
        report(progress, start.min(total));
    }
    // Annotations without a game row (never written by this program) are
    // kept rather than silently dropped.
    dst.execute(
        "INSERT INTO main.annotations (game_id, tree) \
         SELECT game_id, cbdb_compress_annotations(tree) FROM old.annotations \
         WHERE game_id < 0 OR game_id >= ?1",
        params![total],
    )?;
    copy_other_tables(&dst)?;
    dst.execute_batch("COMMIT")?;

    if cancelled() {
        return Err(cancelled_error());
    }
    MetadataDb::create_indexes(&dst)?;
    let analyzed: bool = dst.query_row(
        "SELECT EXISTS (SELECT 1 FROM old.sqlite_schema WHERE name = 'sqlite_stat1')",
        [],
        |row| row.get(0),
    )?;
    dst.execute_batch("DETACH DATABASE old;")?;
    if analyzed {
        dst.execute_batch("ANALYZE;")?;
    }
    dst.execute_batch(&format!(
        "PRAGMA user_version = {METADATA_SCHEMA_VERSION}; PRAGMA journal_mode = WAL;"
    ))?;
    dst.close().map_err(|(_, e)| e)?;
    fs::File::open(tmp)?.sync_all()?;
    Ok(())
}

/// Columns of `table` present in both the new and the old schema, in the
/// new table's order.
fn shared_columns(dst: &Connection, table: &str) -> Result<Vec<String>> {
    let columns = |schema: &str| -> Result<Vec<String>> {
        let mut stmt = dst.prepare(&format!("PRAGMA {schema}.table_info(\"{table}\")"))?;
        let names = stmt
            .query_map([], |row| row.get::<_, String>(1))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(names)
    };
    let old = columns("old")?;
    Ok(columns("main")?
        .into_iter()
        .filter(|name| old.contains(name))
        .collect())
}

/// Copies every other table verbatim. A table the new schema lacks is
/// recreated from its own definition, so nothing is lost.
fn copy_other_tables(dst: &Connection) -> Result<()> {
    let tables: Vec<(String, String)> = {
        let mut stmt = dst.prepare(
            "SELECT name, sql FROM old.sqlite_schema WHERE type = 'table' \
             AND name NOT LIKE 'sqlite_%' AND name NOT IN ('metadata', 'annotations')",
        )?;
        stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?
    };
    for (table, sql) in tables {
        let exists: bool = dst.query_row(
            "SELECT EXISTS (SELECT 1 FROM main.sqlite_schema WHERE type = 'table' AND name = ?1)",
            params![table],
            |row| row.get(0),
        )?;
        if !exists {
            dst.execute_batch(&sql)?;
        }
        let columns = shared_columns(dst, &table)?
            .iter()
            .map(|column| format!("\"{column}\""))
            .collect::<Vec<_>>()
            .join(", ");
        dst.execute_batch(&format!(
            "INSERT OR REPLACE INTO main.\"{table}\" ({columns}) \
             SELECT {columns} FROM old.\"{table}\";"
        ))?;
    }
    Ok(())
}

fn register_functions(conn: &Connection) -> Result<()> {
    let flags = FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC;
    conn.create_scalar_function("cbdb_compact_tags", 1, flags, |ctx| {
        let value = ctx.get_raw(0);
        Ok(match metadata_codec::compact_custom_tags(value) {
            Some(bytes) => Value::Blob(bytes),
            None => Value::from(value),
        })
    })?;
    conn.create_scalar_function("cbdb_compress_annotations", 1, flags, |ctx| {
        let value = ctx.get_raw(0);
        Ok(match value {
            // The JSON is compressed byte for byte, never reparsed.
            ValueRef::Text(json) => Value::Blob(
                metadata_codec::compress_annotation_json(json)
                    .map_err(|e| rusqlite::Error::UserFunctionError(Box::new(e)))?,
            ),
            other => Value::from(other),
        })
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::annotation::{AnnotatedGame, AnnotatedMove};
    use crate::types::GameTags;

    fn annotated(comment: &str) -> AnnotatedGame {
        AnnotatedGame {
            initial_comment: Some(comment.into()),
            initial_tags: Vec::new(),
            moves: vec![AnnotatedMove {
                san: "e4".into(),
                uci: "e2e4".into(),
                nags: vec![1],
                comment: None,
                tags: Vec::new(),
                variations: Vec::new(),
            }],
        }
    }

    /// A schema-v6 file the way an older build left it: JSON payloads,
    /// extra settings, an unreadable row and an unknown table.
    fn v6_fixture() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let db = MetadataDb::open(dir.path()).unwrap();
        let conn = db.conn_for_tests();
        for id in 0..250u32 {
            let tags = GameTags {
                white: Some(format!("White {id}")),
                ..GameTags::default()
            };
            db.append(id, &tags, 40).unwrap();
        }
        conn.execute_batch(
            "UPDATE metadata SET custom_tags = '[[\"ECO\",\"B90\"],[\"WhiteFideId\",\"1503014\"]]'
                 WHERE game_id % 2 = 0;
             UPDATE metadata SET custom_tags = 'not json' WHERE game_id = 7;
             UPDATE metadata SET deleted = 1 WHERE game_id = 3;
             INSERT INTO db_settings (key, value) VALUES ('custom.setting', 'kept');
             DELETE FROM db_settings WHERE key = 'book.start_backfilled';
             INSERT INTO ops_journal (txn, op) VALUES (41, 'ingest');
             CREATE TABLE future_table (k TEXT PRIMARY KEY, v BLOB);
             INSERT INTO future_table VALUES ('a', x'0102');
             PRAGMA user_version = 6;",
        )
        .unwrap();
        for id in [0u32, 5, 249] {
            let json = serde_json::to_string(&annotated(&format!("game {id}"))).unwrap();
            conn.execute(
                "INSERT INTO annotations (game_id, tree) VALUES (?1, ?2)",
                params![id, json],
            )
            .unwrap();
        }
        drop(db);
        dir
    }

    #[test]
    fn rebuild_compacts_payloads_and_keeps_everything_else() {
        let dir = v6_fixture();
        assert!(needs_rebuild(dir.path()).unwrap());
        let before = MetadataDb::open_existing(dir.path()).unwrap();
        let tags_before: Vec<_> = (0..250).map(|id| before.get_custom_tags(id).ok()).collect();
        drop(before);

        let mut events = Vec::new();
        let mut observer = |p: OperationProgress| events.push((p.current, p.total));
        let mut progress: Option<&mut dyn FnMut(OperationProgress)> = Some(&mut observer);
        let report = rebuild(dir.path(), None, &mut progress).unwrap();
        assert!(report.bytes_after > 0);
        assert_eq!(events.first(), Some(&(0, Some(250))));
        assert_eq!(events.last(), Some(&(250, Some(250))));
        assert!(!needs_rebuild(dir.path()).unwrap());
        assert!(!dir.path().join("metadata.db.tmp").exists());

        let db = MetadataDb::open_existing(dir.path()).unwrap();
        // The rebuild lands on the current schema, opening column included.
        assert_eq!(
            MetadataDb::schema_version(db.conn_for_tests()).unwrap(),
            METADATA_SCHEMA_VERSION
        );
        assert_eq!(db.list_all().unwrap()[0].opening, None);
        let conn = db.conn_for_tests();
        for id in 0..250u32 {
            assert_eq!(
                db.get_custom_tags(id).ok(),
                tags_before[id as usize],
                "game {id}"
            );
        }
        let kinds: Vec<(String, i64)> = conn
            .prepare("SELECT typeof(custom_tags), COUNT(*) FROM metadata GROUP BY 1 ORDER BY 1")
            .unwrap()
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        // 125 compacted rows, the unreadable one kept verbatim.
        assert_eq!(
            kinds,
            vec![
                ("blob".into(), 125),
                ("null".into(), 124),
                ("text".into(), 1)
            ]
        );
        for id in [0u32, 5, 249] {
            assert_eq!(
                db.get_annotations(id).unwrap(),
                Some(annotated(&format!("game {id}")))
            );
        }
        assert!(db.get_annotations(1).unwrap().is_none());
        assert!(db.is_deleted(3).unwrap());
        assert_eq!(
            db.get_by_id(42).unwrap().unwrap().white.as_deref(),
            Some("White 42")
        );
        assert_eq!(db.last_committed_txn().unwrap(), 41);
        assert_eq!(
            db.db_setting("custom.setting").unwrap().as_deref(),
            Some("kept")
        );
        // The source was never backfilled; the rebuild must not claim it was.
        assert!(db.db_setting("book.start_backfilled").unwrap().is_none());
        let future: Vec<u8> = conn
            .query_row("SELECT v FROM future_table WHERE k = 'a'", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(future, vec![1, 2]);
        let indexes: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_schema WHERE type = 'index' AND name LIKE 'idx_metadata_%'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(indexes, 8);
        let facts_triggers: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_schema WHERE type = 'trigger' AND name LIKE 'facts_gen_%'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(facts_triggers, 2);
        let mode: String = conn
            .query_row("PRAGMA journal_mode", [], |row| row.get(0))
            .unwrap();
        assert_eq!(mode, "wal");
        drop(db);

        // Rerunning on a v7 file is a plain copy.
        let again = rebuild(dir.path(), None, &mut None).unwrap();
        assert_eq!(again.bytes_before, report.bytes_after);
    }

    #[test]
    fn cancelled_rebuild_leaves_the_original() {
        let dir = v6_fixture();
        let flag = AtomicBool::new(true);
        let err = rebuild(dir.path(), Some(&flag), &mut None).unwrap_err();
        assert!(err.to_string().contains("cancelled"), "{err}");
        assert!(!dir.path().join("metadata.db.tmp").exists());
        assert!(needs_rebuild(dir.path()).unwrap());
        let db = MetadataDb::open_existing(dir.path()).unwrap();
        assert_eq!(db.get_custom_tags(0).unwrap().len(), 2);
        assert!(db.get_annotations(5).unwrap().is_some());
    }

    #[test]
    fn leftover_temp_file_is_replaced() {
        let dir = v6_fixture();
        fs::write(dir.path().join("metadata.db.tmp"), b"half-written").unwrap();
        fs::write(dir.path().join("metadata.db.tmp-journal"), b"junk").unwrap();
        rebuild(dir.path(), None, &mut None).unwrap();
        assert!(!dir.path().join("metadata.db.tmp-journal").exists());
        let db = MetadataDb::open_existing(dir.path()).unwrap();
        assert_eq!(db.get_custom_tags(2).unwrap().len(), 2);
    }

    #[test]
    fn new_databases_start_at_the_current_version() {
        let dir = tempfile::tempdir().unwrap();
        let db = MetadataDb::open(dir.path()).unwrap();
        assert_eq!(
            MetadataDb::schema_version(db.conn_for_tests()).unwrap(),
            METADATA_SCHEMA_VERSION
        );
        drop(db);
        assert!(!needs_rebuild(dir.path()).unwrap());
        // Reopening never lowers the stamp.
        drop(MetadataDb::open_existing(dir.path()).unwrap());
        assert!(!needs_rebuild(dir.path()).unwrap());
    }
}
