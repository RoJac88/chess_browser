//! Global tracker store (`trackers.db`).
//!
//! Trackers and their database associations live here, independent of any
//! database file. The store is a small SQLite database in the app data
//! directory; see [`TrackerStore::open_default`].

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OptionalExtension, params};

use crate::Result;
use crate::ChessBrowserError;

use super::model::{
    Association, Provider, Tracker, TrackerId, TrackerSpec, TrackerWithAssociations,
};

/// Schema version stored in `PRAGMA user_version`.
///
/// v2 adds per-association retry state (`next_attempt_at`, `consecutive_failures`)
/// so partial/transient-failed runs resume on a short backoff instead of being
/// treated as fresh for the full staleness window.
///
/// v3 adds the global per-tracker run lease (`running_*` on `trackers`) so the
/// CLI and GUI can never run the same tracker at once and either can see that
/// the other is running.
const TRACKER_SCHEMA_VERSION: i64 = 3;

/// How long a run lease stays valid without a heartbeat. A crashed or killed
/// runner self-expires after this window so it can be retried.
pub const RUN_LEASE_TTL_SECS: i64 = 15 * 60;

pub struct TrackerStore {
    conn: Connection,
}

impl TrackerStore {
    /// Opens (creating if needed) the tracker store at `path`, migrating older
    /// schemas in place.
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)?;
        conn.execute_batch("PRAGMA journal_mode=WAL; PRAGMA busy_timeout=5000; PRAGMA foreign_keys=ON;")?;
        let version: i64 =
            conn.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS trackers (
                id                INTEGER PRIMARY KEY AUTOINCREMENT,
                name              TEXT NOT NULL UNIQUE,
                provider          TEXT NOT NULL,
                resource_type     TEXT NOT NULL,
                spec_json         TEXT NOT NULL,
                stale_after_secs  INTEGER NOT NULL,
                created_at        INTEGER NOT NULL,
                updated_at        INTEGER NOT NULL,
                running_owner     TEXT,
                running_database  TEXT,
                running_since     INTEGER,
                running_heartbeat INTEGER
            );
            CREATE TABLE IF NOT EXISTS tracker_associations (
                tracker_id          INTEGER NOT NULL,
                database_path       TEXT NOT NULL,
                cursor_json         TEXT,
                last_run_at         INTEGER,
                last_success_at     INTEGER,
                last_error          TEXT,
                games_imported_total INTEGER NOT NULL DEFAULT 0,
                next_attempt_at      INTEGER,
                consecutive_failures INTEGER NOT NULL DEFAULT 0,
                PRIMARY KEY (tracker_id, database_path),
                FOREIGN KEY (tracker_id) REFERENCES trackers(id) ON DELETE CASCADE
            );",
        )?;
        if version < 2 {
            add_column_if_missing(
                &conn,
                "tracker_associations",
                "next_attempt_at",
                "INTEGER",
            )?;
            add_column_if_missing(
                &conn,
                "tracker_associations",
                "consecutive_failures",
                "INTEGER NOT NULL DEFAULT 0",
            )?;
        }
        if version < 3 {
            add_column_if_missing(&conn, "trackers", "running_owner", "TEXT")?;
            add_column_if_missing(&conn, "trackers", "running_database", "TEXT")?;
            add_column_if_missing(&conn, "trackers", "running_since", "INTEGER")?;
            add_column_if_missing(&conn, "trackers", "running_heartbeat", "INTEGER")?;
        }
        conn.execute_batch(&format!("PRAGMA user_version = {TRACKER_SCHEMA_VERSION};"))?;
        Ok(Self { conn })
    }

    /// Opens the store in the app data directory (`<data>/trackers.db`).
    pub fn open_default() -> Result<Self> {
        Self::open(&crate::paths::data_dir().join("trackers.db"))
    }

    pub fn create_tracker(
        &self,
        name: &str,
        provider: Provider,
        spec: &TrackerSpec,
        stale_after_secs: i64,
        now: i64,
    ) -> Result<Tracker> {
        if stale_after_secs <= 0 {
            return Err(ChessBrowserError::Tracker(
                "stale-after must be a positive duration".into(),
            ));
        }
        let spec_json = serde_json::to_string(spec)?;
        self.conn
            .execute(
                "INSERT INTO trackers
                     (name, provider, resource_type, spec_json, stale_after_secs, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
                params![
                    name,
                    provider.as_str(),
                    spec.resource_type().as_str(),
                    spec_json,
                    stale_after_secs,
                    now
                ],
            )
            .map_err(|error| map_unique_name(error, name))?;
        let id = self.conn.last_insert_rowid();
        Ok(Tracker {
            id: TrackerId(id),
            name: name.to_string(),
            provider,
            spec: spec.clone(),
            stale_after_secs,
            created_at: now,
            updated_at: now,
        })
    }

    pub fn get_tracker(&self, id: TrackerId) -> Result<Option<Tracker>> {
        self.conn
            .query_row(
                "SELECT id, name, provider, spec_json, stale_after_secs, created_at, updated_at
                 FROM trackers WHERE id = ?1",
                params![id.0],
                row_to_tracker,
            )
            .optional()
            .map_err(Into::into)
    }

    pub fn get_tracker_by_name(&self, name: &str) -> Result<Option<Tracker>> {
        self.conn
            .query_row(
                "SELECT id, name, provider, spec_json, stale_after_secs, created_at, updated_at
                 FROM trackers WHERE name = ?1",
                params![name],
                row_to_tracker,
            )
            .optional()
            .map_err(Into::into)
    }

    pub fn list_trackers(&self) -> Result<Vec<Tracker>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, name, provider, spec_json, stale_after_secs, created_at, updated_at
             FROM trackers ORDER BY name",
        )?;
        let rows = stmt.query_map([], row_to_tracker)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    /// Updates a tracker's name, spec and staleness. Changing the spec resets
    /// every association's cursor: the previous fetch frontier may not be
    /// valid for the new target/filters.
    pub fn update_tracker(
        &self,
        id: TrackerId,
        name: &str,
        spec: &TrackerSpec,
        stale_after_secs: i64,
        now: i64,
    ) -> Result<Tracker> {
        let existing = self
            .get_tracker(id)?
            .ok_or_else(|| ChessBrowserError::Tracker(format!("tracker {id} not found")))?;
        if stale_after_secs <= 0 {
            return Err(ChessBrowserError::Tracker(
                "stale-after must be a positive duration".into(),
            ));
        }
        let spec_changed = existing.spec != *spec;
        let spec_json = serde_json::to_string(spec)?;
        self.conn
            .execute(
                "UPDATE trackers
                 SET name = ?2, spec_json = ?3, resource_type = ?4,
                     stale_after_secs = ?5, updated_at = ?6
                 WHERE id = ?1",
                params![
                    id.0,
                    name,
                    spec_json,
                    spec.resource_type().as_str(),
                    stale_after_secs,
                    now
                ],
            )
            .map_err(|error| map_unique_name(error, name))?;
        if spec_changed {
            self.conn.execute(
                "UPDATE tracker_associations
                 SET cursor_json = NULL, next_attempt_at = NULL, consecutive_failures = 0
                 WHERE tracker_id = ?1",
                params![id.0],
            )?;
        }
        Ok(Tracker {
            id,
            name: name.to_string(),
            provider: existing.provider,
            spec: spec.clone(),
            stale_after_secs,
            created_at: existing.created_at,
            updated_at: now,
        })
    }

    /// Deletes a tracker and (via cascade) its associations.
    pub fn delete_tracker(&self, id: TrackerId) -> Result<bool> {
        let removed = self
            .conn
            .execute("DELETE FROM trackers WHERE id = ?1", params![id.0])?;
        Ok(removed > 0)
    }

    /// Associates a tracker with a database (idempotent).
    pub fn associate(&self, id: TrackerId, database_path: &Path) -> Result<()> {
        let path = canonical_database_path(database_path);
        self.conn.execute(
            "INSERT OR IGNORE INTO tracker_associations (tracker_id, database_path)
             VALUES (?1, ?2)",
            params![id.0, path.to_string_lossy()],
        )?;
        Ok(())
    }

    /// Removes an association. Returns false when there was none.
    pub fn disassociate(&self, id: TrackerId, database_path: &Path) -> Result<bool> {
        let path = canonical_database_path(database_path);
        let removed = self.conn.execute(
            "DELETE FROM tracker_associations WHERE tracker_id = ?1 AND database_path = ?2",
            params![id.0, path.to_string_lossy()],
        )?;
        Ok(removed > 0)
    }

    pub fn get_association(
        &self,
        id: TrackerId,
        database_path: &Path,
    ) -> Result<Option<Association>> {
        let path = canonical_database_path(database_path);
        self.conn
            .query_row(
                "SELECT tracker_id, database_path, cursor_json, last_run_at,
                        last_success_at, last_error, games_imported_total,
                        next_attempt_at, consecutive_failures
                 FROM tracker_associations
                 WHERE tracker_id = ?1 AND database_path = ?2",
                params![id.0, path.to_string_lossy()],
                row_to_association,
            )
            .optional()
            .map_err(Into::into)
    }

    pub fn associations_for_tracker(&self, id: TrackerId) -> Result<Vec<Association>> {
        let mut stmt = self.conn.prepare(
            "SELECT tracker_id, database_path, cursor_json, last_run_at,
                    last_success_at, last_error, games_imported_total,
                        next_attempt_at, consecutive_failures
             FROM tracker_associations WHERE tracker_id = ?1
             ORDER BY database_path",
        )?;
        let rows = stmt.query_map(params![id.0], row_to_association)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn associations_for_database(&self, database_path: &Path) -> Result<Vec<Association>> {
        let path = canonical_database_path(database_path);
        let mut stmt = self.conn.prepare(
            "SELECT tracker_id, database_path, cursor_json, last_run_at,
                    last_success_at, last_error, games_imported_total,
                        next_attempt_at, consecutive_failures
             FROM tracker_associations WHERE database_path = ?1
             ORDER BY tracker_id",
        )?;
        let rows = stmt.query_map(params![path.to_string_lossy()], row_to_association)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    /// All trackers with their associations grouped in, for `tracker list`.
    pub fn list_trackers_with_associations(&self) -> Result<Vec<TrackerWithAssociations>> {
        let trackers = self.list_trackers()?;
        let mut by_tracker: HashMap<i64, Vec<Association>> = HashMap::new();
        {
            let mut stmt = self.conn.prepare(
                "SELECT tracker_id, database_path, cursor_json, last_run_at,
                        last_success_at, last_error, games_imported_total,
                        next_attempt_at, consecutive_failures
                 FROM tracker_associations ORDER BY database_path",
            )?;
            let rows = stmt.query_map([], row_to_association)?;
            for row in rows {
                let assoc = row?;
                by_tracker.entry(assoc.tracker_id.0).or_default().push(assoc);
            }
        }
        Ok(trackers
            .into_iter()
            .map(|tracker| {
                let associations = by_tracker.remove(&tracker.id.0).unwrap_or_default();
                TrackerWithAssociations {
                    tracker,
                    associations,
                }
            })
            .collect())
    }

    /// Records a successful run: advance the cursor and refresh timestamps.
    pub fn record_run_success(
        &self,
        id: TrackerId,
        database_path: &Path,
        next_cursor: Option<&str>,
        games_added: u32,
        now: i64,
    ) -> Result<()> {
        let path = canonical_database_path(database_path);
        self.conn.execute(
            "UPDATE tracker_associations
             SET cursor_json = COALESCE(?3, cursor_json),
                 last_run_at = ?4,
                 last_success_at = ?4,
                 last_error = NULL,
                 next_attempt_at = NULL,
                 consecutive_failures = 0,
                 games_imported_total = games_imported_total + ?5
             WHERE tracker_id = ?1 AND database_path = ?2",
            params![id.0, path.to_string_lossy(), next_cursor, now, games_added],
        )?;
        Ok(())
    }

    /// Records a run that stopped at a run cap with more work remaining:
    /// progress is kept and the association is scheduled to resume after
    /// `retry_at` (a short backoff), rather than being treated as fresh for
    /// the whole staleness window.
    pub fn record_run_partial(
        &self,
        id: TrackerId,
        database_path: &Path,
        next_cursor: Option<&str>,
        games_added: u32,
        now: i64,
        retry_at: i64,
    ) -> Result<()> {
        let path = canonical_database_path(database_path);
        self.conn.execute(
            "UPDATE tracker_associations
             SET cursor_json = COALESCE(?3, cursor_json),
                 last_run_at = ?4,
                 last_success_at = ?4,
                 last_error = NULL,
                 next_attempt_at = ?6,
                 consecutive_failures = 0,
                 games_imported_total = games_imported_total + ?5
             WHERE tracker_id = ?1 AND database_path = ?2",
            params![
                id.0,
                path.to_string_lossy(),
                next_cursor,
                now,
                games_added,
                retry_at
            ],
        )?;
        Ok(())
    }

    /// Records a failed run: store the error, persist the frontier through the
    /// last good page so the next attempt resumes, and schedule `retry_at`
    /// after growing the consecutive-failure count. The cursor is untouched
    /// when `cursor` is `None`.
    pub fn record_run_error(
        &self,
        id: TrackerId,
        database_path: &Path,
        error: &str,
        cursor: Option<&str>,
        now: i64,
        retry_at: i64,
    ) -> Result<()> {
        let path = canonical_database_path(database_path);
        self.conn.execute(
            "UPDATE tracker_associations
             SET cursor_json = COALESCE(?5, cursor_json),
                 last_run_at = ?3,
                 last_error = ?4,
                 next_attempt_at = ?6,
                 consecutive_failures = consecutive_failures + 1
             WHERE tracker_id = ?1 AND database_path = ?2",
            params![
                id.0,
                path.to_string_lossy(),
                now,
                error,
                cursor,
                retry_at
            ],
        )?;
        Ok(())
    }

    /// Attempts to take the global run lease for `id`. Succeeds only when no
    /// live lease is held (a previous holder whose heartbeat went stale past
    /// `ttl_secs` is reclaimable). Returns whether the lease was acquired; the
    /// caller must later [`heartbeat_run`] and [`end_run`] with the same owner.
    pub fn try_begin_run(
        &self,
        id: TrackerId,
        database_path: &Path,
        owner: &str,
        now: i64,
        ttl_secs: i64,
    ) -> Result<bool> {
        let path = canonical_database_path(database_path);
        let stale_before = now.saturating_sub(ttl_secs);
        let changed = self.conn.execute(
            "UPDATE trackers
             SET running_owner = ?2, running_database = ?3,
                 running_since = ?4, running_heartbeat = ?4
             WHERE id = ?1
               AND (running_owner IS NULL
                    OR running_heartbeat IS NULL
                    OR running_heartbeat < ?5)",
            params![id.0, owner, path.to_string_lossy(), now, stale_before],
        )?;
        Ok(changed > 0)
    }

    /// Refreshes the lease heartbeat so the run is not considered stale.
    pub fn heartbeat_run(&self, id: TrackerId, owner: &str, now: i64) -> Result<()> {
        self.conn.execute(
            "UPDATE trackers SET running_heartbeat = ?3
             WHERE id = ?1 AND running_owner = ?2",
            params![id.0, owner, now],
        )?;
        Ok(())
    }

    /// Releases the lease. Only clears state owned by `owner`, so a run cannot
    /// clobber a lease another process reclaimed after a stall.
    pub fn end_run(&self, id: TrackerId, owner: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE trackers
             SET running_owner = NULL, running_database = NULL,
                 running_since = NULL, running_heartbeat = NULL
             WHERE id = ?1 AND running_owner = ?2",
            params![id.0, owner],
        )?;
        Ok(())
    }

    /// Whether `id` currently holds a live run lease.
    pub fn is_running(&self, id: TrackerId, now: i64, ttl_secs: i64) -> Result<bool> {
        Ok(self
            .running_since(id, now, ttl_secs)?
            .is_some())
    }

    /// The live run's start time, when a run is in progress.
    pub fn running_since(
        &self,
        id: TrackerId,
        now: i64,
        ttl_secs: i64,
    ) -> Result<Option<i64>> {
        let stale_before = now.saturating_sub(ttl_secs);
        self.conn
            .query_row(
                "SELECT running_since FROM trackers
                 WHERE id = ?1 AND running_owner IS NOT NULL
                   AND running_heartbeat IS NOT NULL AND running_heartbeat >= ?2",
                params![id.0, stale_before],
                |row| row.get(0),
            )
            .optional()
            .map_err(Into::into)
    }
}

fn row_to_tracker(row: &rusqlite::Row<'_>) -> rusqlite::Result<Tracker> {
    let provider_raw: String = row.get(2)?;
    let spec_json: String = row.get(3)?;
    let provider = Provider::parse(&provider_raw).ok_or_else(|| {
        rusqlite::Error::FromSqlConversionFailure(
            2,
            rusqlite::types::Type::Text,
            Box::new(ChessBrowserError::Tracker(format!(
                "unknown provider '{provider_raw}'"
            ))),
        )
    })?;
    let spec: TrackerSpec = serde_json::from_str(&spec_json).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(3, rusqlite::types::Type::Text, Box::new(error))
    })?;
    Ok(Tracker {
        id: TrackerId(row.get(0)?),
        name: row.get(1)?,
        provider,
        spec,
        stale_after_secs: row.get(4)?,
        created_at: row.get(5)?,
        updated_at: row.get(6)?,
    })
}

fn row_to_association(row: &rusqlite::Row<'_>) -> rusqlite::Result<Association> {
    Ok(Association {
        tracker_id: TrackerId(row.get(0)?),
        database_path: PathBuf::from(row.get::<_, String>(1)?),
        cursor_json: row.get(2)?,
        last_run_at: row.get(3)?,
        last_success_at: row.get(4)?,
        last_error: row.get(5)?,
        games_imported_total: row.get(6)?,
        next_attempt_at: row.get(7)?,
        consecutive_failures: row.get(8)?,
    })
}

fn map_unique_name(error: rusqlite::Error, name: &str) -> ChessBrowserError {
    if let rusqlite::Error::SqliteFailure(inner, _) = &error
        && inner.code == rusqlite::ErrorCode::ConstraintViolation
    {
        return ChessBrowserError::Tracker(format!("a tracker named '{name}' already exists"));
    }
    error.into()
}

/// Best-effort canonical form of a database path so the same database is
/// recognized regardless of how it was spelled. Falls back to the input when
/// the path cannot be canonicalized.
pub(crate) fn canonical_database_path(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Adds a column only when the table does not already have it, so migrating an
/// older store is idempotent.
fn add_column_if_missing(
    conn: &Connection,
    table: &str,
    column: &str,
    declaration: &str,
) -> Result<()> {
    let mut stmt = conn.prepare(&format!("PRAGMA table_info({table})"))?;
    let exists = stmt
        .query_map([], |row| row.get::<_, String>(1))?
        .filter_map(std::result::Result::ok)
        .any(|name| name == column);
    drop(stmt);
    if !exists {
        conn.execute_batch(&format!(
            "ALTER TABLE {table} ADD COLUMN {column} {declaration};"
        ))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tracker::model::{GameFilters, TrackerSpec};

    fn store() -> (tempfile::TempDir, TrackerStore) {
        let dir = tempfile::tempdir().unwrap();
        let store = TrackerStore::open(&dir.path().join("trackers.db")).unwrap();
        (dir, store)
    }

    fn spec(player: &str) -> TrackerSpec {
        TrackerSpec::player_games(player, GameFilters::default())
    }

    #[test]
    fn create_get_and_unique_name() {
        let (_dir, store) = store();
        let created = store
            .create_tracker("games", Provider::Lichess, &spec("alice"), 3600, 100)
            .unwrap();
        assert_eq!(created.id.0, 1);
        assert_eq!(store.get_tracker(created.id).unwrap().unwrap(), created);
        assert!(
            store
                .create_tracker("games", Provider::Lichess, &spec("bob"), 3600, 100)
                .is_err()
        );
        assert_eq!(store.list_trackers().unwrap().len(), 1);
    }

    #[test]
    fn update_changes_spec_and_resets_cursor() {
        let (dir, store) = store();
        let created = store
            .create_tracker("games", Provider::Lichess, &spec("alice"), 3600, 0)
            .unwrap();
        let db = dir.path().join("db.cbdb");
        std::fs::create_dir_all(&db).unwrap();
        store.associate(created.id, &db).unwrap();
        store
            .record_run_success(created.id, &db, Some("{\"since_ms\":1}"), 3, 10)
            .unwrap();

        let association = store.get_association(created.id, &db).unwrap().unwrap();
        assert_eq!(association.cursor_json.as_deref(), Some("{\"since_ms\":1}"));
        assert_eq!(association.games_imported_total, 3);

        let updated = store
            .update_tracker(created.id, "renamed", &spec("bob"), 7200, 20)
            .unwrap();
        assert_eq!(updated.name, "renamed");
        assert_eq!(updated.stale_after_secs, 7200);
        assert!(
            matches!(updated.spec, TrackerSpec::PlayerGames { ref username, .. } if username == "bob")
        );

        let association = store.get_association(created.id, &db).unwrap().unwrap();
        assert!(association.cursor_json.is_none(), "spec change resets cursor");
        assert_eq!(association.games_imported_total, 3, "totals are preserved");
    }

    #[test]
    fn associate_is_idempotent_and_disassociate_removes() {
        let (dir, store) = store();
        let created = store
            .create_tracker("games", Provider::Lichess, &spec("alice"), 3600, 0)
            .unwrap();
        let db = dir.path().join("db.cbdb");
        std::fs::create_dir_all(&db).unwrap();
        store.associate(created.id, &db).unwrap();
        store.associate(created.id, &db).unwrap();
        assert_eq!(store.associations_for_tracker(created.id).unwrap().len(), 1);
        assert_eq!(
            store.list_trackers_with_associations().unwrap()[0]
                .associations
                .len(),
            1
        );
        assert!(store.disassociate(created.id, &db).unwrap());
        assert!(!store.disassociate(created.id, &db).unwrap());
    }

    #[test]
    fn delete_cascades_associations() {
        let (dir, store) = store();
        let created = store
            .create_tracker("games", Provider::Lichess, &spec("alice"), 3600, 0)
            .unwrap();
        let db = dir.path().join("db.cbdb");
        std::fs::create_dir_all(&db).unwrap();
        store.associate(created.id, &db).unwrap();
        assert!(store.delete_tracker(created.id).unwrap());
        assert!(store.get_tracker(created.id).unwrap().is_none());
        assert!(store.associations_for_tracker(created.id).unwrap().is_empty());
    }

    #[test]
    fn retry_state_transitions_and_due_logic() {
        let (dir, store) = store();
        let created = store
            .create_tracker("games", Provider::Lichess, &spec("alice"), 3600, 0)
            .unwrap();
        let db = dir.path().join("db.cbdb");
        std::fs::create_dir_all(&db).unwrap();
        store.associate(created.id, &db).unwrap();

        // First failure: one failure, backoff scheduled, cursor kept.
        store
            .record_run_error(created.id, &db, "boom", Some("c1"), 100, 130)
            .unwrap();
        let association = store.get_association(created.id, &db).unwrap().unwrap();
        assert_eq!(association.consecutive_failures, 1);
        assert_eq!(association.next_attempt_at, Some(130));
        assert_eq!(association.cursor_json.as_deref(), Some("c1"));
        assert!(!association.is_due(3600, 129, false));
        assert!(association.is_due(3600, 130, false));
        assert!(association.is_due(3600, 100, true), "force bypasses backoff");

        // Second failure: counter grows; a `None` cursor leaves it untouched.
        store
            .record_run_error(created.id, &db, "boom", None, 200, 260)
            .unwrap();
        let association = store.get_association(created.id, &db).unwrap().unwrap();
        assert_eq!(association.consecutive_failures, 2);
        assert_eq!(association.next_attempt_at, Some(260));
        assert_eq!(association.cursor_json.as_deref(), Some("c1"));

        // Partial run: failures reset, short resume scheduled, progress kept.
        store
            .record_run_partial(created.id, &db, Some("c2"), 5, 300, 330)
            .unwrap();
        let association = store.get_association(created.id, &db).unwrap().unwrap();
        assert_eq!(association.consecutive_failures, 0);
        assert_eq!(association.next_attempt_at, Some(330));
        assert_eq!(association.games_imported_total, 5);
        assert!(association.last_error.is_none());
        assert_eq!(association.cursor_json.as_deref(), Some("c2"));

        // Success clears the retry schedule and keeps accumulating.
        store
            .record_run_success(created.id, &db, Some("c3"), 2, 400)
            .unwrap();
        let association = store.get_association(created.id, &db).unwrap().unwrap();
        assert_eq!(association.consecutive_failures, 0);
        assert_eq!(association.next_attempt_at, None);
        assert_eq!(association.games_imported_total, 7);
        assert!(!association.is_due(3600, 401, false));
        assert!(association.is_due(0, 401, false), "zero window is always due");
    }

    #[test]
    fn run_lease_is_exclusive_and_expires() {
        let (dir, store) = store();
        let created = store
            .create_tracker("games", Provider::Lichess, &spec("alice"), 3600, 0)
            .unwrap();
        let db = dir.path().join("db.cbdb");
        std::fs::create_dir_all(&db).unwrap();
        store.associate(created.id, &db).unwrap();

        assert!(store.try_begin_run(created.id, &db, "a", 100, 600).unwrap());
        assert!(store.is_running(created.id, 100, 600).unwrap());
        assert_eq!(store.running_since(created.id, 100, 600).unwrap(), Some(100));
        // A second owner is refused while the lease is live.
        assert!(!store.try_begin_run(created.id, &db, "b", 100, 600).unwrap());

        // Heartbeat keeps it live past the original window.
        store.heartbeat_run(created.id, "a", 200).unwrap();
        assert!(store.is_running(created.id, 700, 600).unwrap());

        // A stale lease (heartbeat older than the TTL) is reclaimable.
        assert!(store.try_begin_run(created.id, &db, "c", 900, 600).unwrap());
        // The previous owner must not release the new lease.
        store.end_run(created.id, "a").unwrap();
        assert!(store.is_running(created.id, 900, 600).unwrap());
        // The current owner releases it.
        store.end_run(created.id, "c").unwrap();
        assert!(!store.is_running(created.id, 900, 600).unwrap());
    }

    #[test]
    fn migrates_v1_associations_to_v2() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("trackers.db");
        {
            let conn = rusqlite::Connection::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE tracker_associations (
                    tracker_id          INTEGER NOT NULL,
                    database_path       TEXT NOT NULL,
                    cursor_json         TEXT,
                    last_run_at         INTEGER,
                    last_success_at     INTEGER,
                    last_error          TEXT,
                    games_imported_total INTEGER NOT NULL DEFAULT 0,
                    PRIMARY KEY (tracker_id, database_path)
                );
                PRAGMA user_version = 1;",
            )
            .unwrap();
        }
        let store = TrackerStore::open(&path).unwrap();
        let created = store
            .create_tracker("games", Provider::Lichess, &spec("alice"), 3600, 0)
            .unwrap();
        let db = dir.path().join("db.cbdb");
        std::fs::create_dir_all(&db).unwrap();
        store.associate(created.id, &db).unwrap();
        store
            .record_run_partial(created.id, &db, Some("c1"), 1, 10, 40)
            .unwrap();
        let association = store.get_association(created.id, &db).unwrap().unwrap();
        assert_eq!(association.next_attempt_at, Some(40));
        assert_eq!(association.consecutive_failures, 0);
    }
}
