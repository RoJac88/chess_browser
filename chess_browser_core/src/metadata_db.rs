use std::collections::{HashMap, HashSet};
use std::path::Path;

use rusqlite::{
    Connection, OpenFlags, OptionalExtension, Transaction, TransactionBehavior, params,
};

use crate::ChessBrowserError;
use crate::Result;
use crate::annotation::AnnotatedGame;
use crate::crosstable::{TournamentGame, TournamentSide};
use crate::types::*;

/// Current metadata schema version (`PRAGMA user_version`). v1 added the
/// `custom_tags` column for lossless round-tripping of non-standard PGN
/// tags; v2 adds import-source attribution (the per-game `source_hash`
/// column and the `sources` ledger table); v3 adds the `db_settings`
/// key-value table for per-database settings (once the import
/// compression level, now `facts.gen`); v4 adds the `sources.partial` flag
/// marking sources whose last import was cancelled before completion; v5
/// adds the
/// opening-book start-position columns (`is_standard_start`,
/// `first_move_uci`) plus a partial index so `START_FEN` book queries are a
/// single indexed `GROUP BY`; v6 adds tracker support: `external_ids`
/// (stable `(provider, external_id) -> game_id` identity for incremental
/// fetch/cursor/dedup) and `game_trackers` (many-to-many "tracked by"
/// attribution, independent of the file-source ledger). Independent of the
/// binary format's component versions.
///
/// v7 stores `custom_tags` and `annotations.tree` as compact BLOBs (see
/// [`crate::metadata_codec`]). Unlike v1–v6 it is never reached in place:
/// a new database starts at v7, and `migrate` rebuilds an older file into a
/// fresh one (see [`crate::metadata_rebuild`]). Readers accept both
/// encodings and writers always use the compact one, so a v6 file stays
/// fully usable until it is rebuilt.
///
/// v8 adds the `opening_key` column (see [`crate::openings::OpeningKey`]):
/// in place on a v7 file, and as part of the rebuild for older ones. A v6
/// file gains the column too, so queries need no special case, but keeps
/// its stamp until it is rebuilt.
pub(crate) const METADATA_SCHEMA_VERSION: i64 = 8;

/// The version a rebuild first reaches: files below it need
/// [`crate::metadata_rebuild::rebuild`].
pub(crate) const REBUILT_SCHEMA_VERSION: i64 = 7;

/// Newest version opening a database upgrades it to in place: v1–v6 only
/// add tables and columns.
const ADDITIVE_SCHEMA_VERSION: i64 = 6;

/// Tables of a new database: the current column set of every addition, in
/// the order those additions append them. `IF NOT EXISTS`
/// leaves older tables to [`MetadataDb::migrate`].
const CREATE_TABLES_SQL: &str = "
    CREATE TABLE IF NOT EXISTS metadata (
        game_id           INTEGER PRIMARY KEY,
        white             TEXT,
        black             TEXT,
        white_elo         INTEGER,
        black_elo         INTEGER,
        event             TEXT,
        site              TEXT,
        date_year         INTEGER,
        date_month        INTEGER,
        date_day          INTEGER,
        round             TEXT,
        result            INTEGER,
        moves             INTEGER NOT NULL DEFAULT 0,
        deleted           INTEGER NOT NULL DEFAULT 0,
        custom_tags       BLOB,
        source_hash       INTEGER,
        is_standard_start INTEGER NOT NULL DEFAULT 0,
        first_move_uci    TEXT,
        opening_key       INTEGER
    );
    CREATE TABLE IF NOT EXISTS annotations (
        game_id INTEGER PRIMARY KEY,
        tree    BLOB NOT NULL,
        FOREIGN KEY (game_id) REFERENCES metadata(game_id)
    );";

/// Query indexes, created after [`MetadataDb::migrate`] so legacy
/// databases already have every column they cover.
const CREATE_INDEXES_SQL: &str = "
    CREATE INDEX IF NOT EXISTS idx_metadata_white ON metadata(white);
    CREATE INDEX IF NOT EXISTS idx_metadata_black ON metadata(black);
    CREATE INDEX IF NOT EXISTS idx_metadata_event ON metadata(event);
    CREATE INDEX IF NOT EXISTS idx_metadata_white_elo ON metadata(white_elo);
    CREATE INDEX IF NOT EXISTS idx_metadata_black_elo ON metadata(black_elo);
    CREATE INDEX IF NOT EXISTS idx_metadata_date ON metadata(date_year, date_month, date_day);
    CREATE INDEX IF NOT EXISTS idx_metadata_deleted ON metadata(game_id) WHERE deleted = 1;
    CREATE INDEX IF NOT EXISTS idx_metadata_book_start
        ON metadata(is_standard_start, first_move_uci) WHERE deleted = 0;";

/// Standard initial position FEN shared by the book start-position fast
/// path. Kept here (rather than importing the ChessBase decoder) so both
/// ingest and backfill classify rows identically.
pub(crate) const STANDARD_START_FEN: &str =
    "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

/// Derives the book start-position columns from a stored game: standard
/// start plus a first mainline move. Non-standard starts and empty mainlines
/// yield `(false, None)` and fall back to the replay scan.
pub(crate) fn book_start_for_game(initial_fen: &str, first_move_uci: Option<&str>) -> (bool, Option<String>) {
    if initial_fen == STANDARD_START_FEN {
        match first_move_uci {
            Some(uci) if !uci.is_empty() => (true, Some(uci.to_string())),
            _ => (false, None),
        }
    } else {
        (false, None)
    }
}

/// The `db_settings` key recording that every game has its `opening_key`.
/// Its value is the [`crate::openings::data_fingerprint`] the games were
/// classified with, so an updated data set shows as unclassified again.
const OPENINGS_CLASSIFIED_KEY: &str = "openings.classified";

/// Index behind sorting and ECO filters on the opening. Built once every
/// game has a key (see [`MetadataDb::mark_openings_classified`]): on a
/// database upgraded to v8 the column starts empty, and indexing millions
/// of empty values when the file opens would only slow the open down.
const OPENING_INDEX_SQL: &str =
    "CREATE INDEX IF NOT EXISTS idx_metadata_opening ON metadata(opening_key);";

/// Columns derived from a game's moves rather than its tags, written with
/// its row: the move count, the book start-position columns (v5) and the
/// opening (v8).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct MoveColumns<'a> {
    pub moves: u16,
    pub is_standard_start: bool,
    /// Stored for standard starts only (see [`book_start_for_game`]).
    pub first_move_uci: Option<&'a str>,
    /// `None` when no position of the game is named.
    pub opening: Option<crate::openings::OpeningKey>,
}

impl<'a> MoveColumns<'a> {
    /// The columns of a game from its initial position and main-line moves
    /// (UCI), replaying its opening to classify it.
    pub fn for_game<S: AsRef<str>>(initial_fen: &str, moves: &'a [S]) -> Self {
        let first = moves.first().map(AsRef::as_ref);
        let (is_standard_start, _) = book_start_for_game(initial_fen, first);
        Self {
            moves: moves.len() as u16,
            is_standard_start,
            first_move_uci: if is_standard_start { first } else { None },
            opening: crate::openings::classify_game_key(initial_fen, moves),
        }
    }
}

/// `opening_key` as stored: NULL for a game not classified yet (only rows
/// from before v8), 0 for one without a named position.
pub(crate) fn stored_opening(key: Option<crate::openings::OpeningKey>) -> i64 {
    key.map_or(0, |key| i64::from(key.get()))
}

/// SQLite's default bound parameter limit is 999.
/// We insert candidates in chunks below that limit to stay safe.
const CANDIDATE_BATCH_SIZE: usize = 900;

pub(crate) struct MetadataDb {
    conn: Connection,
}

/// One row of the `START_FEN` fast-path aggregation: `(first-move UCI,
/// result, mover's Elo)`. Deleted games and rows without a first move never
/// leave SQLite.
pub(crate) type BookStartRow = (String, Option<GameResult>, Option<u16>);

/// Soft-delete flag, result and Elo of one game, exactly as opening-book
/// aggregation needs them (see [`MetadataDb::book_rows`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct BookGameMeta {
    pub deleted: bool,
    pub result: Option<GameResult>,
    pub white_elo: Option<u16>,
    pub black_elo: Option<u16>,
}

/// RAII guard for a manual `BEGIN`/`COMMIT` transaction. Rolls the
/// transaction back if it is dropped without being committed.
pub(crate) struct MetadataTx<'a> {
    conn: &'a Connection,
    committed: bool,
}

impl MetadataTx<'_> {
    pub fn commit(mut self) -> Result<()> {
        self.conn.execute_batch("COMMIT")?;
        self.committed = true;
        Ok(())
    }
}

impl Drop for MetadataTx<'_> {
    fn drop(&mut self) {
        if !self.committed {
            let _ = self.conn.execute_batch("ROLLBACK");
        }
    }
}

fn row_to_listed_game(row: &rusqlite::Row) -> rusqlite::Result<ListedGame> {
    let id = CbdbGameId(row.get::<_, i64>(0)? as u32);
    let date_year: Option<i64> = row.get(7)?;
    let date_month: Option<i64> = row.get(8)?;
    let date_day: Option<i64> = row.get(9)?;
    let date = Some(GameDate {
        year: date_year.map(|v| v as u16),
        month: date_month.map(|v| v as u8),
        day: date_day.map(|v| v as u8),
    });
    let result_int: Option<i64> = row.get(11)?;
    let result = result_int.map(|v| match v {
        1 => GameResult::WhiteWins,
        2 => GameResult::BlackWins,
        3 => GameResult::Draw,
        _ => GameResult::Unknown,
    });

    Ok(ListedGame {
        id,
        white: row.get(1)?,
        black: row.get(2)?,
        white_elo: row.get::<_, Option<i64>>(3)?.map(|v| v as u16),
        black_elo: row.get::<_, Option<i64>>(4)?.map(|v| v as u16),
        event: row.get(5)?,
        site: row.get(6)?,
        date,
        round: row.get(10)?,
        result,
        moves: row.get::<_, i64>(12)? as u16,
        deleted: row.get::<_, i64>(13)? != 0,
        opening: row
            .get::<_, Option<i64>>(14)?
            .and_then(crate::openings::OpeningKey::from_stored),
    })
}

/// Compiles `query` into the WHERE clause via the shared predicate tree
/// (`filter_tree`), which is the single semantic source for both this store
/// and the in-memory PGN filter. The SQL backend encoding is selected here.
fn build_where_clause(query: &MetadataQuery) -> (String, Vec<Box<dyn rusqlite::types::ToSql>>) {
    let filter = crate::filter_tree::GameFilter::from_metadata_query(
        query,
        crate::filter_tree::FilterBackend::Sql,
    );
    crate::filter_tree::sql_where_clause(&filter)
}

/// One row of the source-attribution ledger snapshot:
/// `(file_hash, live_games, restorable_games, expected_count, partial)`.
pub(crate) type SourceCountsRow = (u64, u64, u64, Option<u64>, bool);

impl MetadataDb {
    pub fn open(db_path: &Path) -> Result<Self> {
        let conn = Connection::open(db_path.join("metadata.db"))?;
        Self::init(&conn)?;
        Ok(Self { conn })
    }

    pub fn open_existing(db_path: &Path) -> Result<Self> {
        let path = db_path.join("metadata.db");
        let conn = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        Self::init(&conn)?;
        Ok(Self { conn })
    }

    /// Prepares a connection: refuses newer schemas, switches to WAL,
    /// brings an older schema up to [`ADDITIVE_SCHEMA_VERSION`] and
    /// recreates missing indexes. A database without tables starts at
    /// [`METADATA_SCHEMA_VERSION`].
    fn init(conn: &Connection) -> Result<()> {
        conn.execute_batch("PRAGMA busy_timeout = 5000;")?;
        Self::check_schema_version(conn)?;
        conn.execute_batch("PRAGMA journal_mode=WAL;")?;
        // Reading the schema and upgrading it is one write transaction.
        // Without it, two connections opening an older file at once (a
        // window and a status query, say) both find a column missing, both
        // add it, and the second fails. Now the second waits for the first
        // (the busy timeout above) and finds the schema done.
        let upgrade = Transaction::new_unchecked(conn, TransactionBehavior::Immediate)?;
        let fresh = !Self::has_table(conn, "metadata")?;
        Self::create_schema(conn)?;
        if fresh {
            conn.execute_batch(&format!("PRAGMA user_version = {METADATA_SCHEMA_VERSION};"))?;
        }
        upgrade.commit()?;
        // Self-heal after `migrate` (legacy databases gain the `deleted`
        // column first): recreate the query indexes when missing. `IF NOT
        // EXISTS` is a cheap schema check on healthy databases, and after a
        // crash mid-bulk-import (indexes dropped outside a transaction) this
        // rebuilds them so the database opens fully indexed instead of
        // scanning the metadata table for every query.
        // Outside the transaction: `IF NOT EXISTS` already tolerates a
        // concurrent opener, and a rebuild after a crashed import can take
        // minutes.
        Self::create_indexes(conn)?;
        Ok(())
    }

    fn has_table(conn: &Connection, name: &str) -> Result<bool> {
        Ok(conn
            .query_row(
                "SELECT 1 FROM sqlite_schema WHERE type = 'table' AND name = ?1",
                params![name],
                |_| Ok(()),
            )
            .optional()?
            .is_some())
    }

    /// Creates every table and trigger, or upgrades an older schema up to
    /// [`ADDITIVE_SCHEMA_VERSION`]. Idempotent; indexes are separate (see
    /// [`Self::create_indexes`]).
    pub(crate) fn create_schema(conn: &Connection) -> Result<()> {
        Self::ensure_ops_table(conn)?;
        conn.execute_batch(CREATE_TABLES_SQL)?;
        Self::migrate(conn)
    }

    pub(crate) fn create_indexes(conn: &Connection) -> Result<()> {
        conn.execute_batch(CREATE_INDEXES_SQL)?;
        if Self::openings_classified(conn)? {
            conn.execute_batch(OPENING_INDEX_SQL)?;
        }
        Ok(())
    }

    /// The schema version stamped on a connection's database.
    pub(crate) fn schema_version(conn: &Connection) -> Result<i64> {
        Ok(conn.query_row("PRAGMA user_version", [], |row| row.get(0))?)
    }

    /// Refuses a `metadata.db` whose schema is newer than this build's.
    /// Runs before any statement that writes, so an older build never
    /// stamps its own `user_version` over a newer schema or "repairs"
    /// tables it does not know.
    fn check_schema_version(conn: &Connection) -> Result<()> {
        let found = Self::schema_version(conn)?;
        if found > METADATA_SCHEMA_VERSION {
            return Err(ChessBrowserError::IncompatibleVersion {
                found: u16::try_from(found).unwrap_or(u16::MAX),
                supported: METADATA_SCHEMA_VERSION as u16,
            });
        }
        Ok(())
    }

    /// Adds columns introduced after the initial schema was deployed. Newer
    /// databases already have them; older ones are upgraded in place so the
    /// file format version never needs to change for metadata-only additions.
    fn migrate(conn: &Connection) -> Result<()> {
        let has_deleted: bool = conn
            .prepare("PRAGMA table_info(metadata)")?
            .query_map([], |row| row.get::<_, String>(1))?
            .collect::<rusqlite::Result<Vec<_>>>()?
            .iter()
            .any(|name| name == "deleted");
        if !has_deleted {
            conn.execute_batch(
                "ALTER TABLE metadata ADD COLUMN deleted INTEGER NOT NULL DEFAULT 0",
            )?;
        }

        // v1: opaque JSON column for non-standard PGN tags.
        let has_custom_tags: bool = conn
            .prepare("PRAGMA table_info(metadata)")?
            .query_map([], |row| row.get::<_, String>(1))?
            .collect::<rusqlite::Result<Vec<_>>>()?
            .iter()
            .any(|name| name == "custom_tags");
        if !has_custom_tags {
            conn.execute_batch("ALTER TABLE metadata ADD COLUMN custom_tags TEXT;")?;
        }

        // v2: import-source attribution. `source_hash` names the registered
        // file (xxh3-64 of its bytes at import time) a game came from; NULL
        // means the game has no registered source (pasted, created manually,
        // imported by an older build, or edited into a new identity). The
        // `sources` table is the per-file ledger: `expected` counts the
        // games the file contributed, so live/deleted rows can be compared
        // against it without ever re-reading the source file.
        let has_source_hash: bool = conn
            .prepare("PRAGMA table_info(metadata)")?
            .query_map([], |row| row.get::<_, String>(1))?
            .collect::<rusqlite::Result<Vec<_>>>()?
            .iter()
            .any(|name| name == "source_hash");
        if !has_source_hash {
            conn.execute_batch("ALTER TABLE metadata ADD COLUMN source_hash INTEGER;")?;
        }
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS sources (
                file_hash INTEGER PRIMARY KEY,
                expected  INTEGER NOT NULL,
                partial   INTEGER NOT NULL DEFAULT 0
            );",
        )?;

        // v4: the `partial` flag on the sources ledger. Set when the last
        // import that registered the file was cancelled before completion:
        // the ledger's `expected` only counts committed games, so a
        // half-aborted import would otherwise be indistinguishable from a
        // fully imported one (see `SourcePresence::is_complete`).
        let has_sources_partial: bool = conn
            .prepare("PRAGMA table_info(sources)")?
            .query_map([], |row| row.get::<_, String>(1))?
            .collect::<rusqlite::Result<Vec<_>>>()?
            .iter()
            .any(|name| name == "partial");
        if !has_sources_partial {
            conn.execute_batch(
                "ALTER TABLE sources ADD COLUMN partial INTEGER NOT NULL DEFAULT 0",
            )?;
        }

        // v3: per-database defaults as a generic key-value table, so future
        // defaults do not need another schema bump.
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS db_settings (
                key   TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );",
        )?;

        // v5: opening-book start-position columns. Written atomically with
        // the game row on ingest/edit, so no separate cache invalidation is
        // needed; older rows backfill to (0, NULL) and are repaired by the
        // `build-book-cache` maintenance task.
        let columns: Vec<String> = conn
            .prepare("PRAGMA table_info(metadata)")?
            .query_map([], |row| row.get::<_, String>(1))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        if !columns.iter().any(|name| name == "is_standard_start") {
            conn.execute_batch(
                "ALTER TABLE metadata ADD COLUMN is_standard_start INTEGER NOT NULL DEFAULT 0",
            )?;
        }
        if !columns.iter().any(|name| name == "first_move_uci") {
            conn.execute_batch("ALTER TABLE metadata ADD COLUMN first_move_uci TEXT;")?;
        }
        conn.execute_batch(
            "CREATE INDEX IF NOT EXISTS idx_metadata_book_start ON metadata(is_standard_start, first_move_uci) WHERE deleted = 0;",
        )?;

        // v6: tracker support.
        // `external_ids` is external *identity*: which external game (Lichess
        // game id, later chess.com ids) a stored row corresponds to. Drives
        // incremental fetching and live-update handling; content dedup
        // (`metadata`/`games.idx` identity hashes) remains the correctness
        // backstop.
        // `game_trackers` is "tracked by" attribution, deliberately separate
        // from `source_hash` (file provenance): a game may be tracked by
        // several trackers and may have been imported from a file first.
        // `tracker_id` references the global trackers store (advisory; can
        // dangle after a tracker is deleted).
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS external_ids (
                provider     TEXT NOT NULL,
                external_id  TEXT NOT NULL,
                game_id      INTEGER NOT NULL,
                content_hash INTEGER NOT NULL,
                imported_at  INTEGER NOT NULL,
                PRIMARY KEY (provider, external_id)
            );
            CREATE INDEX IF NOT EXISTS idx_external_ids_game ON external_ids(game_id);
            CREATE TABLE IF NOT EXISTS game_trackers (
                game_id       INTEGER NOT NULL,
                tracker_id    INTEGER NOT NULL,
                first_seen_at INTEGER NOT NULL,
                last_seen_at  INTEGER NOT NULL,
                PRIMARY KEY (game_id, tracker_id)
            );
            CREATE INDEX IF NOT EXISTS idx_game_trackers_tracker ON game_trackers(tracker_id);",
        )?;

        // Generation counter behind `games.facts` (see `crate::facts`):
        // every change to a column the facts file mirrors, and every row
        // deletion, bumps it, whichever code (or build) made the change.
        // Inserts are not tracked: ids only grow, so the facts file sees
        // new games by its row count. Created idempotently on every open;
        // older builds that open the file still run the triggers.
        conn.execute_batch(
            "INSERT OR IGNORE INTO db_settings (key, value) VALUES ('facts.gen', '1');
             CREATE TRIGGER IF NOT EXISTS facts_gen_on_update
             AFTER UPDATE OF game_id, deleted, result, white_elo, black_elo, date_year ON metadata
             WHEN OLD.game_id IS NOT NEW.game_id OR OLD.deleted IS NOT NEW.deleted
               OR OLD.result IS NOT NEW.result OR OLD.white_elo IS NOT NEW.white_elo
               OR OLD.black_elo IS NOT NEW.black_elo OR OLD.date_year IS NOT NEW.date_year
             BEGIN
               UPDATE db_settings SET value = CAST(value AS INTEGER) + 1 WHERE key = 'facts.gen';
             END;
             CREATE TRIGGER IF NOT EXISTS facts_gen_on_delete
             AFTER DELETE ON metadata
             BEGIN
               UPDATE db_settings SET value = CAST(value AS INTEGER) + 1 WHERE key = 'facts.gen';
             END;",
        )?;

        // v8: the opening of each game (see `crate::openings::OpeningKey`),
        // NULL until the game is classified. Every insert of this build
        // carries it; rows from before v8 get it from the `classify-openings`
        // maintenance task, which then sets `OPENINGS_CLASSIFIED_KEY`. A row
        // inserted without it (by an older build, which can still open a v6
        // file) clears that marker again.
        if !columns.iter().any(|name| name == "opening_key") {
            conn.execute_batch("ALTER TABLE metadata ADD COLUMN opening_key INTEGER;")?;
        }
        conn.execute_batch(&format!(
            "CREATE TRIGGER IF NOT EXISTS openings_unclassified_on_insert
             AFTER INSERT ON metadata WHEN NEW.opening_key IS NULL
             BEGIN
               DELETE FROM db_settings WHERE key = '{OPENINGS_CLASSIFIED_KEY}';
             END;"
        ))?;

        // Databases created after v5 start life backfilled (empty is
        // trivially ready; every later insert carries the columns). Legacy
        // databases keep marker absent until the backfill task completes.
        // The same holds for the v8 opening column.
        let total: i64 = conn
            .query_row("SELECT COUNT(*) FROM metadata", [], |row| row.get(0))
            .unwrap_or(0);
        if total == 0 {
            conn.execute(
                "INSERT OR IGNORE INTO db_settings (key, value) VALUES ('book.start_backfilled', '1')",
                [],
            )?;
            Self::set_openings_classified(conn)?;
        }

        // Never lowers a newer stamp: v7 is only ever set on a fresh or
        // rebuilt file, and stays set. v8 only adds a column to v7, so a v7
        // file moves up in place; older files reach v8 by the rebuild.
        let version = Self::schema_version(conn)?;
        if version < ADDITIVE_SCHEMA_VERSION {
            conn.execute_batch(&format!("PRAGMA user_version = {ADDITIVE_SCHEMA_VERSION};"))?;
        } else if version == REBUILT_SCHEMA_VERSION {
            conn.execute_batch(&format!("PRAGMA user_version = {METADATA_SCHEMA_VERSION};"))?;
        }
        Ok(())
    }

    /// Stores the custom tag list (compact form, see
    /// [`crate::metadata_codec`]), replacing any previous value. An empty
    /// list clears the row slot to NULL.
    pub(crate) fn write_custom_tags(&self, game_id: u32, tags: &[(String, String)]) -> Result<()> {
        let value = if tags.is_empty() {
            None
        } else {
            Some(crate::metadata_codec::encode_custom_tags(tags))
        };
        self.conn.execute(
            "UPDATE metadata SET custom_tags = ?1 WHERE game_id = ?2",
            params![value, game_id],
        )?;
        Ok(())
    }

    /// The stored custom tag list, in original file order.
    pub(crate) fn get_custom_tags(&self, game_id: u32) -> Result<Vec<(String, String)>> {
        let value: Option<rusqlite::types::Value> = self
            .conn
            .query_row(
                "SELECT custom_tags FROM metadata WHERE game_id = ?1",
                params![game_id],
                |row| row.get(0),
            )
            .optional()?;
        match value {
            None => Ok(Vec::new()),
            Some(value) => crate::metadata_codec::custom_tags_from_sql((&value).into()),
        }
    }

    /// Sentinel table for the cross-file intent journal: a row written
    /// inside an operation's own SQLite transaction proves that transaction
    /// committed, even if the journal file itself is ambiguous.
    fn ensure_ops_table(conn: &Connection) -> Result<()> {
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS ops_journal (
                txn INTEGER PRIMARY KEY,
                op   TEXT NOT NULL
            );",
        )?;
        Ok(())
    }

    /// Records that transaction `txn` (operation `op`) is committing. Must
    /// be called inside the same transaction it vouches for.
    pub(crate) fn record_txn(&self, txn: u64, op: &str) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO ops_journal (txn, op) VALUES (?1, ?2)",
            params![txn as i64, op],
        )?;
        Ok(())
    }

    /// Highest transaction id known to have committed.
    pub(crate) fn last_committed_txn(&self) -> Result<u64> {
        self.conn
            .query_row("SELECT COALESCE(MAX(txn), 0) FROM ops_journal", [], |row| {
                row.get::<_, i64>(0)
            })
            .map(|v| v.max(0) as u64)
            .map_err(Into::into)
    }

    pub fn begin_transaction(&self) -> Result<MetadataTx<'_>> {
        self.conn.execute_batch("BEGIN")?;
        Ok(MetadataTx {
            conn: &self.conn,
            committed: false,
        })
    }

    /// Reclaims SQLite pages left behind by permanently deleted metadata.
    pub fn vacuum(&self) -> Result<()> {
        self.vacuum_with_cancel(None)
    }

    /// Like [`Self::vacuum`] but aborts with an error when `cancel` is set.
    /// Cancellation is checked from SQLite's progress handler, so it lands
    /// quickly; VACUUM is transactional, so an interrupted run simply rolls
    /// back and can be retried.
    pub fn vacuum_with_cancel(
        &self,
        cancel: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    ) -> Result<()> {
        use std::sync::atomic::Ordering;
        let handler_cancel = cancel.clone();
        if let Some(cancel_flag) = handler_cancel {
            // The progress handler returns true to interrupt the statement.
            self.conn
                .progress_handler(20_000, Some(move || cancel_flag.load(Ordering::Relaxed)));
        }
        let result = self.conn.execute_batch("PRAGMA optimize; VACUUM;");
        let was_cancelled = cancel
            .as_ref()
            .is_some_and(|c| c.load(std::sync::atomic::Ordering::Relaxed));
        if cancel.is_some() {
            self.conn.progress_handler(0, None::<fn() -> bool>);
        }
        result.map_err(|e| {
            if was_cancelled {
                ChessBrowserError::Other("Operation cancelled".into())
            } else {
                e.into()
            }
        })?;
        Ok(())
    }

    // Legacy wrappers kept for test helpers (`pgn_filter`, `pgn_db`,
    // `metadata_db` tests); production ingest/edit paths use the
    // `*_with_book_start` variants that carry the v5 book columns.
    #[allow(dead_code)]
    pub fn append(&self, game_id: u32, tags: &GameTags, moves: u16) -> Result<()> {
        let (date_year, date_month, date_day) = match &tags.date {
            Some(gd) => (
                gd.year.map(|v| v as i64),
                gd.month.map(|v| v as i64),
                gd.day.map(|v| v as i64),
            ),
            None => (None, None, None),
        };

        let mut stmt = self.conn.prepare_cached(
            "INSERT INTO metadata (game_id, white, black, white_elo, black_elo, event, site, date_year, date_month, date_day, round, result, moves)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
        )?;
        stmt.execute(params![
            game_id,
            tags.white,
            tags.black,
            tags.white_elo,
            tags.black_elo,
            tags.event,
            tags.site,
            date_year,
            date_month,
            date_day,
            tags.round,
            encode_result(&tags.result),
            moves,
        ])?;
        Ok(())
    }

    // See `append`: test-helper wrapper; production uses
    // `batch_append_with_book_start`.
    #[allow(dead_code)]
    pub fn batch_append(&self, entries: &[(u32, &GameTags, u16)]) -> Result<()> {
        const BATCH_SIZE: usize = 50;
        const COLS: usize = 13;
        let mut params: Vec<Box<dyn rusqlite::types::ToSql>> = Vec::new();
        let mut sql = String::with_capacity(1024);
        let mut batch_count = 0usize;

        for &(game_id, tags, moves) in entries {
            let (date_year, date_month, date_day) = match &tags.date {
                Some(gd) => (
                    gd.year.map(|v| v as i64),
                    gd.month.map(|v| v as i64),
                    gd.day.map(|v| v as i64),
                ),
                None => (None, None, None),
            };
            if batch_count == 0 {
                sql.push_str(
                    "INSERT INTO metadata (game_id, white, black, white_elo, black_elo, event, site, date_year, date_month, date_day, round, result, moves) VALUES ",
                );
            } else {
                sql.push(',');
            }
            let base = batch_count * COLS;
            sql.push('(');
            for col in 0..COLS {
                if col > 0 {
                    sql.push(',');
                }
                sql.push('?');
                sql.push_str(&(base + col + 1).to_string());
            }
            sql.push(')');
            params.push(Box::new(game_id));
            params.push(Box::new(tags.white.clone()));
            params.push(Box::new(tags.black.clone()));
            params.push(Box::new(tags.white_elo));
            params.push(Box::new(tags.black_elo));
            params.push(Box::new(tags.event.clone()));
            params.push(Box::new(tags.site.clone()));
            params.push(Box::new(date_year));
            params.push(Box::new(date_month));
            params.push(Box::new(date_day));
            params.push(Box::new(tags.round.clone()));
            params.push(Box::new(encode_result(&tags.result)));
            params.push(Box::new(moves));
            batch_count += 1;

            if batch_count == BATCH_SIZE {
                let owned_refs: Vec<&dyn rusqlite::types::ToSql> =
                    params.iter().map(|p| p.as_ref()).collect();
                self.conn
                    .execute(&sql, rusqlite::params_from_iter(owned_refs))?;
                sql.clear();
                params.clear();
                batch_count = 0;
            }
        }

        if batch_count > 0 {
            let owned_refs: Vec<&dyn rusqlite::types::ToSql> =
                params.iter().map(|p| p.as_ref()).collect();
            self.conn
                .execute(&sql, rusqlite::params_from_iter(owned_refs))?;
        }

        Ok(())
    }
    /// Replaces an existing game's metadata row (tags plus move count).
    pub fn update_tags(&self, game_id: u32, tags: &GameTags, moves: u16) -> Result<()> {
        let (date_year, date_month, date_day) = match &tags.date {
            Some(gd) => (
                gd.year.map(|v| v as i64),
                gd.month.map(|v| v as i64),
                gd.day.map(|v| v as i64),
            ),
            None => (None, None, None),
        };

        let mut stmt = self.conn.prepare_cached(
            "UPDATE metadata
             SET white = ?1, black = ?2, white_elo = ?3, black_elo = ?4,
                 event = ?5, site = ?6, date_year = ?7, date_month = ?8,
                 date_day = ?9, round = ?10, result = ?11, moves = ?12
             WHERE game_id = ?13",
        )?;
        stmt.execute(params![
            tags.white,
            tags.black,
            tags.white_elo,
            tags.black_elo,
            tags.event,
            tags.site,
            date_year,
            date_month,
            date_day,
            tags.round,
            encode_result(&tags.result),
            moves,
            game_id,
        ])?;
        Ok(())
    }

    /// Batch insert carrying the columns derived from each game's moves.
    /// Production ingest uses this; the legacy [`Self::batch_append`] leaves
    /// them at their defaults for tests that do not track them.
    pub(crate) fn batch_append_with_move_columns(
        &self,
        entries: &[(u32, &GameTags, MoveColumns<'_>)],
    ) -> Result<()> {
        const BATCH_SIZE: usize = 50;
        const COLS: usize = 16;
        let mut params: Vec<Box<dyn rusqlite::types::ToSql>> = Vec::new();
        let mut sql = String::with_capacity(1024);
        let mut batch_count = 0usize;

        for &(game_id, tags, columns) in entries {
            let (date_year, date_month, date_day) = match &tags.date {
                Some(gd) => (
                    gd.year.map(|v| v as i64),
                    gd.month.map(|v| v as i64),
                    gd.day.map(|v| v as i64),
                ),
                None => (None, None, None),
            };
            if batch_count == 0 {
                sql.push_str(
                    "INSERT INTO metadata (game_id, white, black, white_elo, black_elo, event, site, date_year, date_month, date_day, round, result, moves, is_standard_start, first_move_uci, opening_key) VALUES ",
                );
            } else {
                sql.push(',');
            }
            let base = batch_count * COLS;
            sql.push('(');
            for col in 0..COLS {
                if col > 0 {
                    sql.push(',');
                }
                sql.push('?');
                sql.push_str(&(base + col + 1).to_string());
            }
            sql.push(')');
            params.push(Box::new(game_id));
            params.push(Box::new(tags.white.clone()));
            params.push(Box::new(tags.black.clone()));
            params.push(Box::new(tags.white_elo));
            params.push(Box::new(tags.black_elo));
            params.push(Box::new(tags.event.clone()));
            params.push(Box::new(tags.site.clone()));
            params.push(Box::new(date_year));
            params.push(Box::new(date_month));
            params.push(Box::new(date_day));
            params.push(Box::new(tags.round.clone()));
            params.push(Box::new(encode_result(&tags.result)));
            params.push(Box::new(columns.moves));
            params.push(Box::new(columns.is_standard_start as i64));
            params.push(Box::new(columns.first_move_uci.map(|s| s.to_string())));
            params.push(Box::new(stored_opening(columns.opening)));
            batch_count += 1;

            if batch_count == BATCH_SIZE {
                let owned_refs: Vec<&dyn rusqlite::types::ToSql> =
                    params.iter().map(|p| p.as_ref()).collect();
                self.conn
                    .execute(&sql, rusqlite::params_from_iter(owned_refs))?;
                sql.clear();
                params.clear();
                batch_count = 0;
            }
        }

        if batch_count > 0 {
            let owned_refs: Vec<&dyn rusqlite::types::ToSql> =
                params.iter().map(|p| p.as_ref()).collect();
            self.conn
                .execute(&sql, rusqlite::params_from_iter(owned_refs))?;
        }

        Ok(())
    }

    /// Replaces an existing game's metadata row including the columns
    /// derived from its moves (edit path). The legacy [`Self::update_tags`]
    /// keeps tags-only semantics for callers that do not track them.
    pub(crate) fn update_tags_with_move_columns(
        &self,
        game_id: u32,
        tags: &GameTags,
        columns: MoveColumns<'_>,
    ) -> Result<()> {
        let (date_year, date_month, date_day) = match &tags.date {
            Some(gd) => (
                gd.year.map(|v| v as i64),
                gd.month.map(|v| v as i64),
                gd.day.map(|v| v as i64),
            ),
            None => (None, None, None),
        };

        let mut stmt = self.conn.prepare_cached(
            "UPDATE metadata
             SET white = ?1, black = ?2, white_elo = ?3, black_elo = ?4,
                 event = ?5, site = ?6, date_year = ?7, date_month = ?8,
                 date_day = ?9, round = ?10, result = ?11, moves = ?12,
                 is_standard_start = ?13, first_move_uci = ?14, opening_key = ?15
             WHERE game_id = ?16",
        )?;
        stmt.execute(params![
            tags.white,
            tags.black,
            tags.white_elo,
            tags.black_elo,
            tags.event,
            tags.site,
            date_year,
            date_month,
            date_day,
            tags.round,
            encode_result(&tags.result),
            columns.moves,
            columns.is_standard_start as i64,
            columns.first_move_uci,
            stored_opening(columns.opening),
            game_id,
        ])?;
        Ok(())
    }

    /// Single indexed aggregation backing the `START_FEN` fast path: one row
    /// per `(first_move, result, mover elo)`. Deleted games and rows without
    /// a first move never leave SQLite.
    pub(crate) fn book_start_rows(&self) -> Result<Vec<BookStartRow>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT first_move_uci, result, white_elo FROM metadata
             WHERE deleted = 0 AND is_standard_start = 1 AND first_move_uci IS NOT NULL",
        )?;
        let mut rows = stmt.query([])?;
        let mut out = Vec::new();
        while let Some(row) = rows.next()? {
            let uci: String = row.get(0)?;
            let result_int: Option<i64> = row.get(1)?;
            let result = result_int.map(|v| match v {
                1 => GameResult::WhiteWins,
                2 => GameResult::BlackWins,
                3 => GameResult::Draw,
                _ => GameResult::Unknown,
            });
            let elo = row.get::<_, Option<i64>>(2)?.map(|v| v as u16);
            out.push((uci, result, elo));
        }
        Ok(out)
    }

    /// True when every metadata row carries backfilled book start columns.
    /// Fresh/fully-backfilled DBs serve `START_FEN` from the index; legacy
    /// DBs report false until the `build-book-cache` task completes.
    pub(crate) fn book_start_ready(&self) -> Result<bool> {
        // Rows predating v5 have the v5 columns but were inserted before the
        // backfill marker existed; the marker is set once per database after
        // a full backfill (or on databases created after v5, where every
        // insert already carries the columns).
        let marker: Option<String> = self
            .conn
            .query_row(
                "SELECT value FROM db_settings WHERE key = 'book.start_backfilled'",
                [],
                |row| row.get(0),
            )
            .optional()?;
        if marker.as_deref() == Some("1") {
            return Ok(true);
        }
        let total: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM metadata", [], |row| row.get(0))?;
        if total == 0 {
            return Ok(true);
        }
        Ok(false)
    }

    /// True when every game has its `opening_key`, classified with this
    /// build's opening data. Until then, sorting and filtering by opening
    /// leave out the games without one.
    pub(crate) fn openings_ready(&self) -> Result<bool> {
        Self::openings_classified(&self.conn)
    }

    fn openings_classified(conn: &Connection) -> Result<bool> {
        let marker: Option<String> = conn
            .query_row(
                "SELECT value FROM db_settings WHERE key = ?1",
                params![OPENINGS_CLASSIFIED_KEY],
                |row| row.get(0),
            )
            .optional()?;
        Ok(marker.as_deref() == Some(Self::openings_fingerprint().as_str()))
    }

    fn openings_fingerprint() -> String {
        format!("{:016x}", crate::openings::data_fingerprint())
    }

    fn set_openings_classified(conn: &Connection) -> Result<()> {
        conn.execute(
            "INSERT OR REPLACE INTO db_settings (key, value) VALUES (?1, ?2)",
            params![OPENINGS_CLASSIFIED_KEY, Self::openings_fingerprint()],
        )?;
        Ok(())
    }

    /// Records that every game has its opening key, and builds the index
    /// behind sorting and filtering by it.
    pub(crate) fn mark_openings_classified(&self) -> Result<()> {
        self.conn.execute_batch(OPENING_INDEX_SQL)?;
        Self::set_openings_classified(&self.conn)
    }

    /// Test helper: drops the classified marker, as on a database from
    /// before v8.
    #[cfg(test)]
    pub(crate) fn clear_openings_classified(&self) -> Result<()> {
        self.conn.execute(
            "DELETE FROM db_settings WHERE key = ?1",
            params![OPENINGS_CLASSIFIED_KEY],
        )?;
        Ok(())
    }

    /// Writes the opening keys of a batch of games (classification task).
    pub(crate) fn update_opening_keys(
        &self,
        entries: &[(u32, Option<crate::openings::OpeningKey>)],
    ) -> Result<()> {
        let mut stmt = self
            .conn
            .prepare_cached("UPDATE metadata SET opening_key = ?1 WHERE game_id = ?2")?;
        for &(game_id, opening) in entries {
            stmt.execute(params![stored_opening(opening), game_id])?;
        }
        Ok(())
    }

    pub(crate) fn mark_book_start_backfilled(&self) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO db_settings (key, value) VALUES ('book.start_backfilled', '1')",
            [],
        )?;
        Ok(())
    }

    /// Test/support helper: drops the backfill marker so the legacy replay
    /// path can be exercised on demand. Kept for `database::book` tests;
    /// production never clears the marker.
    #[allow(dead_code)]
    pub(crate) fn clear_book_start_backfilled(&self) -> Result<()> {
        self.conn.execute(
            "DELETE FROM db_settings WHERE key = 'book.start_backfilled'",
            [],
        )?;
        Ok(())
    }

    /// Repairs one batch of rows from stored game data during backfill.
    pub(crate) fn update_book_start_batch(&self, entries: &[(u32, bool, Option<&str>)]) -> Result<()> {
        let mut stmt = self.conn.prepare_cached(
            "UPDATE metadata SET is_standard_start = ?1, first_move_uci = ?2 WHERE game_id = ?3",
        )?;
        for &(game_id, is_standard, first_move) in entries {
            stmt.execute(params![is_standard as i64, first_move, game_id])?;
        }
        Ok(())
    }

    pub fn get_by_id(&self, game_id: u32) -> Result<Option<GameTags>> {
        let mut stmt = self.conn.prepare(
            "SELECT white, black, white_elo, black_elo, event, site,
                    date_year, date_month, date_day, round, result
             FROM metadata WHERE game_id = ?",
        )?;
        let mut rows = stmt.query(params![game_id])?;
        match rows.next()? {
            Some(row) => {
                let date_year: Option<i64> = row.get(6)?;
                let date_month: Option<i64> = row.get(7)?;
                let date_day: Option<i64> = row.get(8)?;
                let result_int: Option<i64> = row.get(10)?;
                Ok(Some(GameTags {
                    white: row.get(0)?,
                    black: row.get(1)?,
                    white_elo: row.get::<_, Option<i64>>(2)?.map(|v| v as u16),
                    black_elo: row.get::<_, Option<i64>>(3)?.map(|v| v as u16),
                    event: row.get(4)?,
                    site: row.get(5)?,
                    date: match (date_year, date_month, date_day) {
                        (Some(_), _, _) | (None, _, _) => Some(GameDate {
                            year: date_year.map(|v| v as u16),
                            month: date_month.map(|v| v as u8),
                            day: date_day.map(|v| v as u8),
                        }),
                    },
                    round: row.get(9)?,
                    result: result_int.map(|v| match v {
                        1 => GameResult::WhiteWins,
                        2 => GameResult::BlackWins,
                        3 => GameResult::Draw,
                        _ => GameResult::Unknown,
                    }),
                }))
            }
            None => Ok(None),
        }
    }

    /// Combined soft-delete flag, result and Elo lookup for opening-book
    /// aggregation. Batched: one query per ≤900-id chunk instead of one
    /// point query per game, which dominates the scan cost on large
    /// position matches. Missing ids are simply absent from the map.
    pub(crate) fn book_rows(&self, ids: &[u32]) -> Result<HashMap<u32, BookGameMeta>> {
        const CHUNK: usize = 900; // stay under SQLite's bound-parameter limit
        let mut out: HashMap<u32, BookGameMeta> = HashMap::with_capacity(ids.len());
        for chunk in ids.chunks(CHUNK) {
            let placeholders = std::iter::repeat_n("?", chunk.len())
                .collect::<Vec<_>>()
                .join(", ");
            let sql = format!("SELECT game_id, deleted, result, white_elo, black_elo FROM metadata WHERE game_id IN ({placeholders})");
            let mut chunk_stmt = self.conn.prepare_cached(&sql)?;
            let params: Vec<i64> = chunk.iter().map(|&id| id as i64).collect();
            let mut rows = chunk_stmt.query(rusqlite::params_from_iter(params))?;
            while let Some(row) = rows.next()? {
                let game_id: i64 = row.get(0)?;
                let deleted: i64 = row.get(1)?;
                let result_int: Option<i64> = row.get(2)?;
                let result = result_int.map(|v| match v {
                    1 => GameResult::WhiteWins,
                    2 => GameResult::BlackWins,
                    3 => GameResult::Draw,
                    _ => GameResult::Unknown,
                });
                out.insert(
                    game_id as u32,
                    BookGameMeta {
                        deleted: deleted != 0,
                        result,
                        white_elo: row.get::<_, Option<i64>>(3)?.map(|v| v as u16),
                        black_elo: row.get::<_, Option<i64>>(4)?.map(|v| v as u16),
                    },
                );
            }
        }
        Ok(out)
    }

    /// Raw connection, for tests that change rows behind the API's back.
    #[cfg(test)]
    pub(crate) fn conn_for_tests(&self) -> &Connection {
        &self.conn
    }

    /// The `facts.gen` counter (see [`crate::facts`]); `None` if missing.
    pub(crate) fn facts_generation(&self) -> Result<Option<u64>> {
        Ok(self
            .db_setting("facts.gen")?
            .and_then(|value| value.trim().parse().ok()))
    }

    /// One past the highest game id (0 when empty).
    pub(crate) fn next_game_id(&self) -> Result<u64> {
        let max: Option<i64> =
            self.conn
                .query_row("SELECT MAX(game_id) FROM metadata", [], |row| row.get(0))?;
        Ok(max.map_or(0, |max| max.max(-1) as u64 + 1))
    }

    /// Visits the facts of every game with id `from` or above, ascending,
    /// and returns the `facts.gen` value they reflect: both are read in one
    /// transaction, so a concurrent change cannot slip between them.
    pub(crate) fn facts_rows_from(
        &self,
        from: u32,
        mut visit: impl FnMut(u32, crate::facts::Fact) -> Result<()>,
    ) -> Result<Option<u64>> {
        // A savepoint, so this also works inside a caller's transaction.
        self.conn.execute_batch("SAVEPOINT facts_read")?;
        let result = (|| {
            let generation = self.facts_generation()?;
            let mut stmt = self.conn.prepare(
                "SELECT game_id, deleted, result, white_elo, black_elo, date_year
                 FROM metadata WHERE game_id >= ?1 ORDER BY game_id",
            )?;
            let mut rows = stmt.query(params![i64::from(from)])?;
            while let Some(row) = rows.next()? {
                let id: i64 = row.get(0)?;
                let Ok(id) = u32::try_from(id) else {
                    continue;
                };
                visit(
                    id,
                    crate::facts::Fact::from_columns(
                        row.get::<_, i64>(1)? != 0,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                    ),
                )?;
            }
            Ok(generation)
        })();
        let _ = self.conn.execute_batch(if result.is_ok() {
            "RELEASE facts_read"
        } else {
            "ROLLBACK TO facts_read; RELEASE facts_read"
        });
        result
    }

    /// The facts of the given games; ids without a row are absent.
    pub(crate) fn facts_rows_for(&self, ids: &[u32]) -> Result<HashMap<u32, crate::facts::Fact>> {
        const CHUNK: usize = 900; // stay under SQLite's bound-parameter limit
        let mut out = HashMap::with_capacity(ids.len());
        for chunk in ids.chunks(CHUNK) {
            let placeholders = std::iter::repeat_n("?", chunk.len())
                .collect::<Vec<_>>()
                .join(", ");
            let sql = format!(
                "SELECT game_id, deleted, result, white_elo, black_elo, date_year \
                 FROM metadata WHERE game_id IN ({placeholders})"
            );
            let mut stmt = self.conn.prepare_cached(&sql)?;
            let params = chunk.iter().map(|&id| i64::from(id));
            let mut rows = stmt.query(rusqlite::params_from_iter(params))?;
            while let Some(row) = rows.next()? {
                let id: i64 = row.get(0)?;
                out.insert(
                    id as u32,
                    crate::facts::Fact::from_columns(
                        row.get::<_, i64>(1)? != 0,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                    ),
                );
            }
        }
        Ok(out)
    }

    pub fn write_annotations(&self, game_id: u32, annotations: &AnnotatedGame) -> Result<()> {
        let tree = crate::metadata_codec::encode_annotations(annotations)?;
        self.conn
            .prepare_cached("INSERT OR REPLACE INTO annotations (game_id, tree) VALUES (?1, ?2)")?
            .execute(rusqlite::params![game_id, tree])?;
        Ok(())
    }

    /// Drops the metadata indexes to speed up bulk inserts during import.
    /// Call `recreate_import_indexes` after the bulk insert completes.
    pub fn drop_import_indexes(&self) -> Result<()> {
        self.conn.execute_batch(
            "DROP INDEX IF EXISTS idx_metadata_white;
             DROP INDEX IF EXISTS idx_metadata_black;
             DROP INDEX IF EXISTS idx_metadata_event;
             DROP INDEX IF EXISTS idx_metadata_white_elo;
             DROP INDEX IF EXISTS idx_metadata_black_elo;
             DROP INDEX IF EXISTS idx_metadata_date;
             DROP INDEX IF EXISTS idx_metadata_book_start;
             DROP INDEX IF EXISTS idx_metadata_opening;",
        )?;
        Ok(())
    }

    /// Recreates the metadata indexes after a bulk insert.
    pub fn recreate_import_indexes(&self) -> Result<()> {
        Self::create_indexes(&self.conn)
    }

    pub fn delete_annotations(&self, game_id: u32) -> Result<()> {
        self.conn.execute(
            "DELETE FROM annotations WHERE game_id = ?",
            rusqlite::params![game_id],
        )?;
        Ok(())
    }

    pub fn get_annotations(&self, game_id: u32) -> Result<Option<AnnotatedGame>> {
        let mut stmt = self
            .conn
            .prepare("SELECT tree FROM annotations WHERE game_id = ?")?;
        let mut rows = stmt.query(rusqlite::params![game_id])?;
        match rows.next()? {
            Some(row) => Ok(Some(crate::metadata_codec::annotations_from_sql(
                row.get_ref(0)?,
            )?)),
            None => Ok(None),
        }
    }

    /// Soft-deletes a game: its metadata row stays (so the game keeps showing
    /// up in listings, marked deleted) but it can no longer be opened or
    /// edited. Returns an error if the game does not exist.
    pub fn soft_delete(&self, game_id: u32) -> Result<()> {
        let affected = self.conn.execute(
            "UPDATE metadata SET deleted = 1 WHERE game_id = ?",
            rusqlite::params![game_id],
        )?;
        if affected == 0 {
            return Err(crate::ChessBrowserError::Other(format!(
                "Game {game_id} not found"
            )));
        }
        Ok(())
    }

    /// Clears the soft-delete flag. Used when a duplicate import brings a
    /// deleted game back to life.
    pub fn restore(&self, game_id: u32) -> Result<()> {
        self.conn.execute(
            "UPDATE metadata SET deleted = 0 WHERE game_id = ?",
            rusqlite::params![game_id],
        )?;
        Ok(())
    }

    pub fn is_deleted(&self, game_id: u32) -> Result<bool> {
        let deleted: i64 = self
            .conn
            .query_row(
                "SELECT deleted FROM metadata WHERE game_id = ?",
                rusqlite::params![game_id],
                |row| row.get(0),
            )
            .optional()?
            .unwrap_or(0);
        Ok(deleted != 0)
    }

    /// Ids of the non-deleted games whose players are both rated at least
    /// `min_elo`.
    pub fn ids_with_min_ratings(&self, min_elo: u16) -> Result<HashSet<u32>> {
        let mut stmt = self.conn.prepare(
            "SELECT game_id FROM metadata WHERE white_elo >= ?1 AND black_elo >= ?1 AND deleted = 0",
        )?;
        let rows = stmt.query_map([i64::from(min_elo)], |row| row.get::<_, i64>(0))?;
        let mut ids = HashSet::new();
        for row in rows {
            ids.insert(row? as u32);
        }
        Ok(ids)
    }

    pub fn deleted_ids(&self) -> Result<HashSet<u32>> {
        let mut stmt = self
            .conn
            .prepare("SELECT game_id FROM metadata WHERE deleted = 1")?;
        let rows = stmt.query_map([], |row| row.get::<_, i64>(0))?;
        let mut ids = HashSet::new();
        for row in rows {
            ids.insert(row? as u32);
        }
        Ok(ids)
    }

    // --- Import-source attribution (metadata schema v2) ---

    /// Ledger state for one source file hash: the tracked expected count
    /// (`None` when the file is untracked) plus how many of its attributed
    /// games are currently live / soft-deleted. `expected - live -
    /// restorable` is the number of empty ledger slots: contributed games
    /// that were purged or edited into a different identity.
    pub(crate) fn source_slot_state(
        &self,
        file_hash: u64,
    ) -> Result<(Option<u64>, u64, u64)> {
        let expected: Option<i64> = self
            .conn
            .query_row(
                "SELECT expected FROM sources WHERE file_hash = ?1",
                params![file_hash as i64],
                |row| row.get(0),
            )
            .optional()?;
        let (live, restorable): (i64, i64) = self.conn.query_row(
            "SELECT COALESCE(SUM(deleted = 0), 0), COALESCE(SUM(deleted = 1), 0)
             FROM metadata WHERE source_hash = ?1",
            params![file_hash as i64],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        Ok((
            expected.map(|v| v.max(0) as u64),
            live.max(0) as u64,
            restorable.max(0) as u64,
        ))
    }

    /// Per-game provenance for `ids`, order-aligned with the input: the
    /// registered source hash each game is attributed to (`None` when the
    /// game has no registered source — pasted, created manually, or
    /// imported by an older build). Read-only.
    pub(crate) fn source_hashes_for_ids(&self, ids: &[u32]) -> Result<Vec<Option<u64>>> {
        let mut by_id: HashMap<u32, Option<u64>> = HashMap::with_capacity(ids.len());
        for chunk in ids.chunks(CANDIDATE_BATCH_SIZE) {
            let placeholders = (0..chunk.len())
                .map(|_| "?")
                .collect::<Vec<_>>()
                .join(", ");
            let sql = format!(
                "SELECT game_id, source_hash FROM metadata WHERE game_id IN ({placeholders})"
            );
            let mut params: Vec<Box<dyn rusqlite::types::ToSql>> =
                Vec::with_capacity(chunk.len());
            params.extend(chunk.iter().map(|id| Box::new(*id) as _));
            let refs: Vec<&dyn rusqlite::types::ToSql> =
                params.iter().map(|p| p.as_ref()).collect();
            let mut stmt = self.conn.prepare(&sql)?;
            let rows = stmt.query_map(refs.as_slice(), |row| {
                Ok((row.get::<_, i64>(0)? as u32, row.get::<_, Option<i64>>(1)?))
            })?;
            for row in rows {
                let (id, hash) = row?;
                // Hashes above i64::MAX store as negative i64 values; the
                // cast recovers the original u64 registry key.
                by_id.insert(id, hash.map(|h| h as u64));
            }
        }
        Ok(ids
            .iter()
            .map(|id| by_id.get(id).copied().flatten())
            .collect())
    }

    /// Attributes persisted games to a source file. Must run inside the
    /// import's SQLite transaction so attribution commits atomically with
    /// the game rows.
    pub(crate) fn attribute_games(&self, file_hash: u64, game_ids: &[u32]) -> Result<()> {
        for chunk in game_ids.chunks(CANDIDATE_BATCH_SIZE) {
            let placeholders = (0..chunk.len())
                .map(|_| "?")
                .collect::<Vec<_>>()
                .join(", ");
            let sql = format!(
                "UPDATE metadata SET source_hash = ? WHERE game_id IN ({placeholders})"
            );
            let mut params: Vec<Box<dyn rusqlite::types::ToSql>> =
                Vec::with_capacity(chunk.len() + 1);
            params.push(Box::new(file_hash as i64));
            params.extend(chunk.iter().map(|id| Box::new(*id) as _));
            let refs: Vec<&dyn rusqlite::types::ToSql> = params.iter().map(|p| p.as_ref()).collect();
            self.conn.execute(&sql, refs.as_slice())?;
        }
        Ok(())
    }

    /// Attributes soft-deleted games being restored by an import to `file_hash`,
    /// but only those with no attribution yet (games contributed by other
    /// files keep their original owner). Returns how many rows were
    /// attributed; each one extends the file's ledger by a new slot.
    pub(crate) fn attribute_restored_games(
        &self,
        file_hash: u64,
        game_ids: &[u32],
    ) -> Result<u64> {
        let mut attributed = 0u64;
        for &id in game_ids {
            let affected = self.conn.execute(
                "UPDATE metadata SET source_hash = ?1 WHERE game_id = ?2 AND source_hash IS NULL",
                params![file_hash as i64, id],
            )?;
            attributed += affected as u64;
        }
        Ok(attributed)
    }

    /// Extends a source file's ledger by `delta` games, creating the row
    /// when the file is tracked for the first time.
    pub(crate) fn sources_track(&self, file_hash: u64, delta: u64) -> Result<()> {
        self.conn.execute(
            "INSERT INTO sources (file_hash, expected) VALUES (?1, ?2)
             ON CONFLICT(file_hash) DO UPDATE SET expected = sources.expected + ?2",
            params![file_hash as i64, delta as i64],
        )?;
        Ok(())
    }

    /// Marks a file as tracked without crediting any games, recording
    /// whether the import that registered it finished cleanly. The
    /// completion state is written here — at scope end / session finish —
    /// and nowhere else: the per-batch `sources_track` grows `expected`
    /// only by committed games, so a cancelled import would otherwise leave
    /// `expected == live` and read as complete. Idempotent.
    pub(crate) fn sources_finalize(&self, file_hash: u64, partial: bool) -> Result<()> {
        self.conn.execute(
            "INSERT INTO sources (file_hash, expected, partial) VALUES (?1, 0, ?2)
             ON CONFLICT(file_hash) DO UPDATE SET partial = ?2",
            params![file_hash as i64, partial],
        )?;
        Ok(())
    }

    /// Drops a game's source attribution: the game no longer carries the
    /// identity its file imported (its identity hash was rewritten by an
    /// edit). The file's ledger slot stays open, so the game is reported
    /// missing from that source until a reimport adds the original back.
    pub(crate) fn clear_game_source(&self, game_id: u32) -> Result<()> {
        self.conn.execute(
            "UPDATE metadata SET source_hash = NULL WHERE game_id = ?1",
            params![game_id],
        )?;
        Ok(())
    }

    // ─── v6: tracker external identity + "tracked by" attribution ──────────

    /// Looks up an external identity, returning `(game_id, content_hash)`.
    pub(crate) fn external_game(
        &self,
        provider: &str,
        external_id: &str,
    ) -> Result<Option<(u32, u64)>> {
        let row = self
            .conn
            .query_row(
                "SELECT game_id, content_hash FROM external_ids
                 WHERE provider = ?1 AND external_id = ?2",
                params![provider, external_id],
                |row| Ok((row.get::<_, i64>(0)? as u32, row.get::<_, i64>(1)? as u64)),
            )
            .optional()?;
        Ok(row)
    }

    /// Records a `(provider, external_id) -> game_id` mapping unless one
    /// already exists (an existing owner is never stolen).
    pub(crate) fn attach_external_id(
        &self,
        provider: &str,
        external_id: &str,
        game_id: u32,
        content_hash: u64,
        imported_at: i64,
    ) -> Result<()> {
        self.conn.execute(
            "INSERT OR IGNORE INTO external_ids
                 (provider, external_id, game_id, content_hash, imported_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                provider,
                external_id,
                game_id,
                content_hash as i64,
                imported_at
            ],
        )?;
        Ok(())
    }

    /// Batch form of [`Self::attach_external_id`], used inside the ingest
    /// transaction; entries are `(external_id, game_id, content_hash)`.
    pub(crate) fn attach_external_ids(
        &self,
        provider: &str,
        entries: &[(String, u32, u64)],
        imported_at: i64,
    ) -> Result<()> {
        if entries.is_empty() {
            return Ok(());
        }
        let mut stmt = self.conn.prepare_cached(
            "INSERT OR IGNORE INTO external_ids
                 (provider, external_id, game_id, content_hash, imported_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
        )?;
        for (external_id, game_id, content_hash) in entries {
            stmt.execute(params![
                provider,
                external_id,
                game_id,
                *content_hash as i64,
                imported_at
            ])?;
        }
        Ok(())
    }

    /// Refreshes the content hash stored against an external identity. Used
    /// when a known external game's content changed (future live/broadcast
    /// support); v1 player games are terminal so this is rarely hit.
    pub(crate) fn update_external_hash(
        &self,
        provider: &str,
        external_id: &str,
        content_hash: u64,
    ) -> Result<()> {
        self.conn.execute(
            "UPDATE external_ids SET content_hash = ?3
             WHERE provider = ?1 AND external_id = ?2",
            params![provider, external_id, content_hash as i64],
        )?;
        Ok(())
    }

    /// Records (or refreshes) "this game is tracked by this tracker".
    pub(crate) fn mark_tracked(&self, game_id: u32, tracker_id: i64, now: i64) -> Result<()> {
        self.conn.execute(
            "INSERT INTO game_trackers (game_id, tracker_id, first_seen_at, last_seen_at)
             VALUES (?1, ?2, ?3, ?3)
             ON CONFLICT(game_id, tracker_id) DO UPDATE SET last_seen_at = ?3",
            params![game_id, tracker_id, now],
        )?;
        Ok(())
    }

    /// Batch form of [`Self::mark_tracked`] for freshly inserted games.
    pub(crate) fn mark_tracked_batch(&self, entries: &[(u32, i64)], now: i64) -> Result<()> {
        if entries.is_empty() {
            return Ok(());
        }
        let mut stmt = self.conn.prepare_cached(
            "INSERT INTO game_trackers (game_id, tracker_id, first_seen_at, last_seen_at)
             VALUES (?1, ?2, ?3, ?3)
             ON CONFLICT(game_id, tracker_id) DO UPDATE SET last_seen_at = ?3",
        )?;
        for (game_id, tracker_id) in entries {
            stmt.execute(params![game_id, tracker_id, now])?;
        }
        Ok(())
    }

    /// Drops every "tracked by" row for a deleted tracker. Best effort and
    /// per-database: `tracker_id` lives in the global store, which cannot
    /// cascade here.
    pub(crate) fn forget_tracker(&self, tracker_id: i64) -> Result<u32> {
        let removed = self.conn.execute(
            "DELETE FROM game_trackers WHERE tracker_id = ?1",
            params![tracker_id],
        )?;
        Ok(removed as u32)
    }

    /// Live/restorable/expected counts per source file hash, for status
    /// snapshots: `(file_hash, live, restorable, expected, partial)`.
    /// Includes tracked files whose attributed games are all gone
    /// (live/restorable 0) and skips untracked hashes.
    pub(crate) fn source_ownership_counts(&self) -> Result<Vec<SourceCountsRow>> {
        let mut out = Vec::new();
        let mut stmt = self.conn.prepare(
            "SELECT m.source_hash,
                    COALESCE(SUM(m.deleted = 0), 0),
                    COALESCE(SUM(m.deleted = 1), 0),
                    s.expected,
                    s.partial
             FROM metadata m LEFT JOIN sources s ON s.file_hash = m.source_hash
             WHERE m.source_hash IS NOT NULL
             GROUP BY m.source_hash",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)? as u64,
                row.get::<_, i64>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, i64>(3)?,
                row.get::<_, i64>(4)? != 0,
            ))
        })?;
        for row in rows {
            let (hash, live, restorable, expected, partial) = row?;
            out.push((
                hash,
                live.max(0) as u64,
                restorable.max(0) as u64,
                Some(expected.max(0) as u64),
                partial,
            ));
        }
        drop(stmt);
        // Tracked files with no attributed rows left (everything purged or
        // edited away) still owe their ledger, so they must be reported.
        let mut stmt = self.conn.prepare(
            "SELECT file_hash, expected, partial FROM sources
             WHERE file_hash NOT IN (
                 SELECT source_hash FROM metadata WHERE source_hash IS NOT NULL
             )",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)? as u64,
                row.get::<_, i64>(1)?,
                row.get::<_, i64>(2)? != 0,
            ))
        })?;
        for row in rows {
            let (hash, expected, partial) = row?;
            out.push((hash, 0, 0, Some(expected.max(0) as u64), partial));
        }
        Ok(out)
    }

    // --- Per-database defaults (metadata schema v3) ---

    /// Reads one stored per-database default; `Ok(None)` when unset.
    pub(crate) fn db_setting(&self, key: &str) -> Result<Option<String>> {
        let value: Option<String> = self
            .conn
            .query_row(
                "SELECT value FROM db_settings WHERE key = ?1",
                params![key],
                |row| row.get(0),
            )
            .optional()?;
        Ok(value)
    }

    /// Physically removes soft-deleted games and renumbers the survivors so
    /// ids stay contiguous, in a single transaction.
    ///
    /// `remap` maps old id -> new id for every game that survives; purged
    /// games are absent from it. Both the `metadata` and `annotations` tables
    /// are updated, and every surviving game is marked live again. Renumbering
    /// uses a two-phase negative-id staging pass so the integer primary key
    /// never collides mid-update.
    /// `sentinel_txn`, when given, records the journal sentinel inside this
    /// same transaction so a crash cannot separate the two.
    ///
    /// The purged rows are identified by the `deleted` flag rather than a
    /// `NOT IN` list over the survivors: the purged set is exactly the
    /// soft-deleted rows at every call site (both `purge_deleted` and the
    /// journal replay, which runs before any other writer can touch the
    /// metadata side), and a bind parameter per survivor would exceed
    /// SQLite's `SQLITE_MAX_VARIABLE_NUMBER` on large databases.
    pub(crate) fn purge(
        &mut self,
        remap: &HashMap<u32, u32>,
        sentinel_txn: Option<u64>,
    ) -> Result<()> {
        if remap.is_empty() {
            return Ok(());
        }

        // Renumbering metadata primary keys mid-transaction would trip the
        // annotations foreign key, so enforcement is disabled for the rewrite
        // and restored afterwards (PRAGMA foreign_keys is a no-op in a tx).
        let fk_before: i64 = self
            .conn
            .query_row("PRAGMA foreign_keys", [], |r| r.get(0))?;
        self.conn.execute_batch("PRAGMA foreign_keys = OFF")?;

        let result = (|| -> Result<()> {
            let tx = self.conn.transaction()?;
            tx.execute(
                "DELETE FROM annotations WHERE game_id IN \
                 (SELECT game_id FROM metadata WHERE deleted = 1)",
                [],
            )?;
            tx.execute("DELETE FROM metadata WHERE deleted = 1", [])?;

            let mut stmt =
                tx.prepare_cached("UPDATE metadata SET game_id = ? WHERE game_id = ?")?;
            for (&old, &new) in remap {
                if old != new {
                    stmt.execute(rusqlite::params![-(new as i64) - 1, old])?;
                }
            }
            for (&old, &new) in remap {
                if old != new {
                    stmt.execute(rusqlite::params![new, -(new as i64) - 1])?;
                }
            }
            drop(stmt);

            let mut stmt =
                tx.prepare_cached("UPDATE annotations SET game_id = ? WHERE game_id = ?")?;
            for (&old, &new) in remap {
                if old != new {
                    stmt.execute(rusqlite::params![-(new as i64) - 1, old])?;
                }
            }
            for (&old, &new) in remap {
                if old != new {
                    stmt.execute(rusqlite::params![new, -(new as i64) - 1])?;
                }
            }
            drop(stmt);

            tx.execute_batch("UPDATE metadata SET deleted = 0")?;
            if let Some(t) = sentinel_txn {
                tx.execute(
                    "INSERT OR REPLACE INTO ops_journal (txn, op) VALUES (?1, 'purge')",
                    params![t as i64],
                )?;
            }
            tx.commit()?;
            Ok(())
        })();

        let _ = self
            .conn
            .execute_batch(&format!("PRAGMA foreign_keys = {fk_before}"));
        result
    }

    pub(crate) fn purge_all(&mut self, sentinel_txn: Option<u64>) -> Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM annotations", [])?;
        tx.execute("DELETE FROM metadata", [])?;
        if let Some(t) = sentinel_txn {
            tx.execute(
                "INSERT OR REPLACE INTO ops_journal (txn, op) VALUES (?1, 'purge')",
                params![t as i64],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn search(
        &mut self,
        query: &MetadataQuery,
        candidates: Option<&[CbdbGameId]>,
    ) -> Result<Vec<CbdbGameId>> {
        let candidates = match candidates {
            Some([]) => return Ok(Vec::new()),
            Some(slice) => slice,
            None => &[],
        };

        let use_temp_table = !candidates.is_empty();
        let (where_clause, param_values) = build_where_clause(query);

        let tx = self.conn.transaction()?;

        if use_temp_table {
            tx.execute_batch("CREATE TEMPORARY TABLE _candidates (game_id INTEGER PRIMARY KEY)")?;
            for chunk in candidates.chunks(CANDIDATE_BATCH_SIZE) {
                let placeholders = (0..chunk.len())
                    .map(|_| "(?)")
                    .collect::<Vec<_>>()
                    .join(", ");
                let sql = format!("INSERT INTO _candidates VALUES {placeholders}");
                tx.execute(
                    &sql,
                    rusqlite::params_from_iter(chunk.iter().map(|id| id.0 as i64)),
                )?;
            }
        }

        let sql: String = if use_temp_table {
            format!(
                "SELECT metadata.game_id FROM metadata \
                 INNER JOIN _candidates c ON metadata.game_id = c.game_id {where_clause}"
            )
        } else {
            format!("SELECT game_id FROM metadata {where_clause}")
        };

        let param_refs: Vec<&dyn rusqlite::types::ToSql> =
            param_values.iter().map(|p| p.as_ref()).collect();
        let mut stmt = tx.prepare(&sql)?;
        let rows = stmt.query_map(param_refs.as_slice(), |row| row.get::<_, i64>(0))?;

        let mut ids = Vec::new();
        for row in rows {
            ids.push(CbdbGameId(row? as u32));
        }

        drop(stmt);
        tx.commit()?;

        Ok(ids)
    }

    pub fn list_players(&self) -> Result<Vec<PlayerEntry>> {
        let mut stmt = self.conn.prepare(
            "SELECT name, COUNT(*) AS games FROM (
                SELECT white AS name, game_id FROM metadata
                WHERE white IS NOT NULL AND white <> ''
                UNION
                SELECT black AS name, game_id FROM metadata
                WHERE black IS NOT NULL AND black <> ''
             )
             GROUP BY name ORDER BY name COLLATE NOCASE",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(PlayerEntry {
                name: row.get(0)?,
                games: row.get::<_, i64>(1)? as u32,
            })
        })?;
        let mut players = Vec::new();
        for row in rows {
            players.push(row?);
        }
        Ok(players)
    }

    pub fn list_events(&self) -> Result<Vec<EventEntry>> {
        let mut stmt = self.conn.prepare(
            "SELECT event, COUNT(*) AS games, MIN(date_year), MAX(date_year) FROM metadata
             WHERE event IS NOT NULL AND event <> ''
             GROUP BY event ORDER BY event COLLATE NOCASE",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(EventEntry {
                name: row.get(0)?,
                games: row.get::<_, i64>(1)? as u32,
                year_from: row.get::<_, Option<i64>>(2)?.map(|v| v as u16),
                year_to: row.get::<_, Option<i64>>(3)?.map(|v| v as u16),
            })
        })?;
        let mut events = Vec::new();
        for row in rows {
            events.push(row?);
        }
        Ok(events)
    }

    pub fn list_all(&self) -> Result<Vec<ListedGame>> {
        let mut stmt = self.conn.prepare(
            "SELECT game_id, white, black, white_elo, black_elo,
                    event, site, date_year, date_month, date_day,
                    round, result, moves, deleted, opening_key
             FROM metadata ORDER BY game_id",
        )?;
        let rows = stmt.query_map([], row_to_listed_game)?;
        let mut games = Vec::new();
        for row in rows {
            games.push(row?);
        }
        Ok(games)
    }

    /// One game as the crosstable sees it; `None` for missing and deleted
    /// games.
    pub(crate) fn tournament_game(&self, game_id: u32) -> Result<Option<TournamentGame>> {
        Ok(self
            .tournament_games("game_id = ?1", params![game_id])?
            .pop())
    }

    /// Every game with exactly this event name.
    pub(crate) fn tournament_games_of_event(&self, event: &str) -> Result<Vec<TournamentGame>> {
        self.tournament_games("event = ?1", params![event])
    }

    /// The games without a real event name played at `site` in any of the
    /// given (year, month) pairs.
    pub(crate) fn tournament_games_at(
        &self,
        site: &str,
        months: &[(u16, u8)],
    ) -> Result<Vec<TournamentGame>> {
        let mut games = Vec::new();
        for (year, month) in months {
            // The unary plus keeps the planner on the date index, which is
            // far more selective than any index on the other columns.
            games.extend(self.tournament_games(
                "date_year = ?1 AND date_month = ?2 AND +site = ?3",
                params![year, month, site],
            )?);
        }
        games.retain(|game| crate::crosstable::is_unnamed(&game.event));
        Ok(games)
    }

    fn tournament_games(
        &self,
        condition: &str,
        params: &[&dyn rusqlite::ToSql],
    ) -> Result<Vec<TournamentGame>> {
        let mut stmt = self.conn.prepare_cached(&format!(
            "SELECT game_id, white, black, white_elo, black_elo,
                    event, site, date_year, date_month, date_day,
                    round, result, moves, deleted, opening_key, custom_tags
             FROM metadata WHERE {condition} AND deleted = 0",
        ))?;
        let mut rows = stmt.query(params)?;
        let mut games = Vec::new();
        while let Some(row) = rows.next()? {
            let listed = row_to_listed_game(row)?;
            let side = |name: Option<String>, elo| TournamentSide {
                name: name.unwrap_or_default(),
                elo,
                ..Default::default()
            };
            let mut game = TournamentGame {
                id: listed.id.0,
                white: side(listed.white, listed.white_elo),
                black: side(listed.black, listed.black_elo),
                event: listed.event.unwrap_or_default(),
                site: listed.site.unwrap_or_default(),
                date: listed.date,
                round: listed.round,
                board: None,
                result: listed.result.unwrap_or(GameResult::Unknown),
                moves: u32::from(listed.moves),
                event_date: None,
                declared: None,
            };
            // Unreadable extra tags cost the details they hold, not the table.
            let tags =
                crate::metadata_codec::custom_tags_from_sql(row.get_ref(15)?).unwrap_or_default();
            crate::crosstable::side_details(
                &mut game,
                tags.iter().map(|(name, value)| (name.as_str(), value.as_str())),
            );
            games.push(game);
        }
        Ok(games)
    }

    /// Paged listing. `include_total = false` lets the caller skip the
    /// COUNT(*) scan when the total is already known (deep paging).
    pub fn list_page_full(
        &self,
        query: &MetadataQuery,
        params: ListParams<'_>,
    ) -> Result<(u64, Vec<ListedGame>)> {
        self.page_rows(query, None, params)
    }

    /// Paged listing over an optional candidate set (position-search results).
    ///
    /// When candidates are provided they are loaded into a temporary table
    /// and joined against `metadata`, so only matching games are counted and
    /// paged; memory stays bounded by the page size.
    pub fn page_rows(
        &self,
        query: &MetadataQuery,
        candidates: Option<&[CbdbGameId]>,
        params: ListParams<'_>,
    ) -> Result<(u64, Vec<ListedGame>)> {
        let ListParams {
            sort,
            descending,
            offset,
            limit,
            include_total,
        } = params;
        let (from_sql, where_values) = self.prepare_paged_source(query, candidates)?;
        let total = if include_total {
            let count_sql = format!("SELECT COUNT(*) FROM {from_sql}");
            count_rows(&self.conn, &count_sql, &where_values)? as u64
        } else {
            0
        };

        let direction = if descending { "DESC" } else { "ASC" };
        let sql = format!(
            "SELECT metadata.game_id, metadata.white, metadata.black, \
                    metadata.white_elo, metadata.black_elo, metadata.event, \
                    metadata.site, metadata.date_year, metadata.date_month, \
                    metadata.date_day, metadata.round, metadata.result, \
                    metadata.moves, metadata.deleted, metadata.opening_key \
             FROM {from_sql} \
             ORDER BY {}, metadata.game_id {direction} LIMIT ? OFFSET ?",
            ordered_expression(qualified_sort_expression(sort), direction)
        );
        let mut params: Vec<Box<dyn rusqlite::types::ToSql>> = where_values;
        params.push(Box::new(limit as i64));
        params.push(Box::new(offset as i64));
        let refs: Vec<&dyn rusqlite::types::ToSql> = params.iter().map(|v| v.as_ref()).collect();
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(refs.as_slice(), row_to_listed_game)?;
        Ok((total, rows.collect::<rusqlite::Result<Vec<_>>>()?))
    }

    /// Paged game-id slices over the same ordering used by [`Self::page_rows`].
    pub fn page_ids(
        &self,
        query: &MetadataQuery,
        candidates: Option<&[CbdbGameId]>,
        sort: &str,
        descending: bool,
        offset: u64,
        limit: u32,
    ) -> Result<(u64, Vec<CbdbGameId>)> {
        let (from_sql, where_values) = self.prepare_paged_source(query, candidates)?;
        let count_sql = format!("SELECT COUNT(*) FROM {from_sql}");
        let total = count_rows(&self.conn, &count_sql, &where_values)? as u64;

        let direction = if descending { "DESC" } else { "ASC" };
        let sql = format!(
            "SELECT metadata.game_id FROM {from_sql} \
             ORDER BY {}, metadata.game_id {direction} LIMIT ? OFFSET ?",
            ordered_expression(qualified_sort_expression(sort), direction)
        );
        let mut params: Vec<Box<dyn rusqlite::types::ToSql>> = where_values;
        params.push(Box::new(limit as i64));
        params.push(Box::new(offset as i64));
        let refs: Vec<&dyn rusqlite::types::ToSql> = params.iter().map(|v| v.as_ref()).collect();
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(refs.as_slice(), |row| row.get::<_, i64>(0))?;
        let mut ids = Vec::with_capacity(limit as usize);
        for row in rows {
            ids.push(CbdbGameId(row? as u32));
        }
        Ok((total, ids))
    }

    /// Counts rows matching `query`, optionally restricted to a deleted flag,
    /// minus any of the given excluded ids that also match. Exclusions are
    /// probed in chunks so the parameter limit is never exceeded.
    pub fn count_matching(
        &self,
        query: &MetadataQuery,
        deleted: Option<bool>,
        excluded: &[CbdbGameId],
    ) -> Result<u64> {
        let deleted_sql = match deleted {
            Some(true) => " AND deleted = 1",
            Some(false) => " AND deleted = 0",
            None => "",
        };
        let (where_clause, values) = build_where_clause(query);
        let sql = format!("SELECT COUNT(*) FROM metadata {where_clause}{deleted_sql}");
        let total = count_rows(&self.conn, &sql, &values)? as u64;
        if excluded.is_empty() {
            return Ok(total);
        }

        let mut excluded_total = 0u64;
        for chunk in excluded.chunks(CANDIDATE_BATCH_SIZE) {
            let placeholders = (0..chunk.len()).map(|_| "?").collect::<Vec<_>>().join(", ");
            let sql = format!(
                "SELECT COUNT(*) FROM metadata {where_clause}{deleted_sql} \
                 AND game_id IN ({placeholders})"
            );
            // Rebuild the parameter list per chunk; the boxed values cannot be
            // cloned. The deleted flag is inlined as a literal above, so only
            // the where-clause values and the chunk ids are bound here.
            let (_, values) = build_where_clause(query);
            let mut params: Vec<Box<dyn rusqlite::types::ToSql>> = values;
            params.extend(chunk.iter().map(|id| Box::new(id.0 as i64) as _));
            excluded_total += count_rows(&self.conn, &sql, &params)? as u64;
        }
        Ok(total.saturating_sub(excluded_total))
    }

    /// Counts how many of the given game ids exist, optionally restricted to
    /// active/deleted rows. Probes in chunks to respect the parameter limit.
    pub fn count_ids(&self, ids: &[CbdbGameId], deleted: Option<bool>) -> Result<u64> {
        if ids.is_empty() {
            return Ok(0);
        }
        let deleted_sql = match deleted {
            Some(true) => " AND deleted = 1",
            Some(false) => " AND deleted = 0",
            None => "",
        };
        let mut total = 0u64;
        for chunk in ids.chunks(CANDIDATE_BATCH_SIZE) {
            let placeholders = (0..chunk.len()).map(|_| "?").collect::<Vec<_>>().join(", ");
            let sql = format!(
                "SELECT COUNT(*) FROM metadata WHERE game_id IN ({placeholders}){deleted_sql}"
            );
            let refs: Vec<&dyn rusqlite::types::ToSql> = chunk
                .iter()
                .map(|id| &id.0 as &dyn rusqlite::types::ToSql)
                .collect();
            total += self
                .conn
                .query_row(&sql, refs.as_slice(), |row| row.get::<_, i64>(0))?
                as u64;
        }
        Ok(total)
    }

    /// All non-deleted (or all) game ids matching a metadata query, ordered by
    /// id. Used to resolve all-matching selectors into concrete id lists.
    pub fn matching_ids(
        &self,
        query: &MetadataQuery,
        only_active: bool,
    ) -> Result<Vec<CbdbGameId>> {
        let (mut where_clause, values) = build_where_clause(query);
        if only_active {
            where_clause.push_str(" AND deleted = 0");
        }
        let sql = format!("SELECT game_id FROM metadata {where_clause} ORDER BY game_id");
        let refs: Vec<&dyn rusqlite::types::ToSql> = values.iter().map(|v| v.as_ref()).collect();
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(refs.as_slice(), |row| row.get::<_, i64>(0))?;
        let mut ids = Vec::new();
        for row in rows {
            ids.push(CbdbGameId(row? as u32));
        }
        Ok(ids)
    }

    /// Counts games among a position-search candidate set, optionally
    /// restricted to active/deleted rows.
    pub fn count_candidates(
        &self,
        candidates: &[CbdbGameId],
        deleted: Option<bool>,
    ) -> Result<u64> {
        if candidates.is_empty() {
            return Ok(0);
        }
        self.load_paged_candidates(candidates)?;
        let deleted_sql = match deleted {
            Some(true) => " AND m.deleted = 1",
            Some(false) => " AND m.deleted = 0",
            None => "",
        };
        let sql = format!(
            "SELECT COUNT(*) FROM _paged_candidates c \
             INNER JOIN metadata m ON c.game_id = m.game_id{deleted_sql}"
        );
        Ok(self.conn.query_row(&sql, [], |row| row.get::<_, i64>(0))? as u64)
    }

    /// Soft-deletes/restores every game matching `query` except `excluded`,
    /// returning the number of rows whose flag actually changed.
    pub fn mark_matching_excluding(
        &mut self,
        query: &MetadataQuery,
        deleted: bool,
        excluded: &[CbdbGameId],
    ) -> Result<u32> {
        if excluded.is_empty() {
            return self.mark_matching(query, deleted);
        }
        let mut changed = 0u32;
        for chunk in excluded.chunks(CANDIDATE_BATCH_SIZE) {
            let placeholders = (0..chunk.len()).map(|_| "?").collect::<Vec<_>>().join(", ");
            let (where_clause, values) = build_where_clause(query);
            let sql = format!(
                "UPDATE metadata SET deleted = ? {where_clause} \
                 AND deleted <> ? AND game_id NOT IN ({placeholders})"
            );
            let mut params: Vec<Box<dyn rusqlite::types::ToSql>> =
                vec![Box::new(deleted as i64), Box::new(deleted as i64)];
            params.extend(values);
            params.extend(chunk.iter().map(|id| Box::new(id.0 as i64) as _));
            let refs: Vec<&dyn rusqlite::types::ToSql> =
                params.iter().map(|v| v.as_ref()).collect();
            changed += self.conn.execute(&sql, refs.as_slice())? as u32;
        }
        Ok(changed)
    }

    /// Builds the `<table/joins> <where>` source for paged queries, creating
    /// the temporary candidate table when needed.
    fn prepare_paged_source(
        &self,
        query: &MetadataQuery,
        candidates: Option<&[CbdbGameId]>,
    ) -> Result<(String, Vec<Box<dyn rusqlite::types::ToSql>>)> {
        let (where_clause, values) = build_where_clause(query);
        match candidates {
            None => Ok((format!("metadata {where_clause}"), values)),
            Some([]) => Ok(("metadata WHERE 0".to_string(), Vec::new())),
            Some(ids) => {
                self.load_paged_candidates(ids)?;
                Ok((
                    format!(
                        "_paged_candidates c INNER JOIN metadata \
                         ON c.game_id = metadata.game_id {where_clause}"
                    ),
                    values,
                ))
            }
        }
    }

    fn load_paged_candidates(&self, candidates: &[CbdbGameId]) -> Result<()> {
        self.conn.execute_batch(
            "DROP TABLE IF EXISTS _paged_candidates;\
             CREATE TEMPORARY TABLE _paged_candidates (game_id INTEGER PRIMARY KEY)",
        )?;
        for chunk in candidates.chunks(CANDIDATE_BATCH_SIZE) {
            let placeholders = (0..chunk.len())
                .map(|_| "(?)")
                .collect::<Vec<_>>()
                .join(", ");
            let sql = format!("INSERT INTO _paged_candidates VALUES {placeholders}");
            self.conn.execute(
                &sql,
                rusqlite::params_from_iter(chunk.iter().map(|id| id.0 as i64)),
            )?;
        }
        Ok(())
    }

    pub fn mark_matching(&mut self, query: &MetadataQuery, deleted: bool) -> Result<u32> {
        let (where_clause, values) = build_where_clause(query);
        let sql = format!("UPDATE metadata SET deleted = ? {where_clause} AND deleted <> ?");
        let mut params: Vec<Box<dyn rusqlite::types::ToSql>> =
            vec![Box::new(deleted as i64), Box::new(deleted as i64)];
        params.extend(values);
        let refs: Vec<&dyn rusqlite::types::ToSql> = params.iter().map(|v| v.as_ref()).collect();
        let changed = self.conn.execute(&sql, refs.as_slice())?;
        Ok(changed as u32)
    }
}

/// Sort expressions qualified with the `metadata` table so they stay
/// unambiguous under a join.
fn qualified_sort_expression(sort: &str) -> &'static str {
    match sort {
        "id" => "metadata.game_id",
        "white" => "metadata.white COLLATE NOCASE",
        "black" => "metadata.black COLLATE NOCASE",
        "white_elo" => "metadata.white_elo",
        "black_elo" => "metadata.black_elo",
        "event" => "metadata.event COLLATE NOCASE",
        "site" => "metadata.site COLLATE NOCASE",
        "result" => "metadata.result",
        "moves" => "metadata.moves",
        "round" => "metadata.round COLLATE NOCASE",
        // One key orders both: by ECO code, then by name within a code.
        "eco" | "opening" => "metadata.opening_key",
        _ => "metadata.date_year, metadata.date_month, metadata.date_day",
    }
}

/// Applies a sort direction to every term of a comma-separated ORDER BY
/// expression so multi-column sorts (e.g. date) flip as a whole.
fn ordered_expression(expr: &str, direction: &str) -> String {
    expr.split(", ")
        .map(|term| format!("{term} {direction}"))
        .collect::<Vec<_>>()
        .join(", ")
}

fn count_rows(
    conn: &Connection,
    full_count_sql: &str,
    values: &[Box<dyn rusqlite::types::ToSql>],
) -> Result<i64> {
    let refs: Vec<&dyn rusqlite::types::ToSql> = values.iter().map(|v| v.as_ref()).collect();
    Ok(conn.query_row(full_count_sql, refs.as_slice(), |row| row.get::<_, i64>(0))?)
}

pub(crate) fn encode_result(result: &Option<GameResult>) -> Option<i64> {
    match result {
        None => None,
        Some(GameResult::WhiteWins) => Some(1),
        Some(GameResult::BlackWins) => Some(2),
        Some(GameResult::Draw) => Some(3),
        Some(GameResult::Unknown) => Some(4),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::CbdbGameId;

    fn setup_db() -> (tempfile::TempDir, MetadataDb) {
        let dir = tempfile::tempdir().unwrap();
        let db = MetadataDb::open(dir.path()).unwrap();
        (dir, db)
    }

    #[test]
    fn test_dropped_transaction_rolls_back() {
        let (_dir, db) = setup_db();

        {
            let _tx = db.begin_transaction().unwrap();
            db.append(1, &GameTags::default(), 0).unwrap();
        }

        assert!(db.get_by_id(1).unwrap().is_none());

        let tx = db.begin_transaction().unwrap();
        db.append(1, &GameTags::default(), 0).unwrap();
        tx.commit().unwrap();
        assert!(db.get_by_id(1).unwrap().is_some());
    }

    #[test]
    fn newer_schema_refuses_open_and_keeps_its_version() {
        let dir = tempfile::tempdir().unwrap();
        drop(MetadataDb::open(dir.path()).unwrap());
        let path = dir.path().join("metadata.db");
        let newer = METADATA_SCHEMA_VERSION + 1;
        Connection::open(&path)
            .unwrap()
            .execute_batch(&format!("PRAGMA user_version = {newer};"))
            .unwrap();

        for result in [
            MetadataDb::open(dir.path()).map(|_| ()),
            MetadataDb::open_existing(dir.path()).map(|_| ()),
        ] {
            match result {
                Err(ChessBrowserError::IncompatibleVersion { found, supported }) => {
                    assert_eq!(i64::from(found), newer);
                    assert_eq!(i64::from(supported), METADATA_SCHEMA_VERSION);
                }
                other => panic!("expected IncompatibleVersion, got {other:?}"),
            }
        }
        let version: i64 = Connection::open(&path)
            .unwrap()
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap();
        assert_eq!(version, newer, "an older build must not restamp the schema");
    }

    /// A metadata file as a build before v8 left it: games without an
    /// `opening_key` column, stamped `version`.
    fn pre_v8_file(version: i64) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let db = MetadataDb::open(dir.path()).unwrap();
        db.append(0, &GameTags::default(), 0).unwrap();
        db.conn_for_tests()
            .execute_batch(&format!(
                "DROP INDEX idx_metadata_opening;
                 DROP TRIGGER openings_unclassified_on_insert;
                 ALTER TABLE metadata DROP COLUMN opening_key;
                 DELETE FROM db_settings WHERE key = '{OPENINGS_CLASSIFIED_KEY}';
                 PRAGMA user_version = {version};"
            ))
            .unwrap();
        dir
    }

    fn has_column(db: &MetadataDb, column: &str) -> bool {
        db.conn_for_tests()
            .prepare("PRAGMA table_info(metadata)")
            .unwrap()
            .query_map([], |row| row.get::<_, String>(1))
            .unwrap()
            .any(|name| name.unwrap() == column)
    }

    fn has_index(db: &MetadataDb, name: &str) -> bool {
        db.conn_for_tests()
            .query_row(
                "SELECT COUNT(*) FROM sqlite_schema WHERE type = 'index' AND name = ?1",
                params![name],
                |row| row.get::<_, i64>(0),
            )
            .unwrap()
            == 1
    }

    #[test]
    fn a_v7_file_moves_to_v8_in_place() {
        let dir = pre_v8_file(7);
        let db = MetadataDb::open_existing(dir.path()).unwrap();
        assert_eq!(MetadataDb::schema_version(db.conn_for_tests()).unwrap(), 8);
        assert!(has_column(&db, "opening_key"));
        // Its games still need classifying, and the index waits for that.
        assert!(!db.openings_ready().unwrap());
        assert!(!has_index(&db, "idx_metadata_opening"));
        assert_eq!(db.list_all().unwrap()[0].opening, None);
        assert!(!crate::metadata_rebuild::needs_rebuild(dir.path()).unwrap());

        db.mark_openings_classified().unwrap();
        assert!(db.openings_ready().unwrap());
        assert!(has_index(&db, "idx_metadata_opening"));
    }

    #[test]
    fn connections_opening_an_older_file_together_all_succeed() {
        // A window opening a database while a status query opens it too:
        // both upgrade the schema, and neither may fail for having found a
        // column missing that the other has just added.
        for _ in 0..20 {
            let dir = pre_v8_file(7);
            let start = std::sync::Barrier::new(4);
            std::thread::scope(|scope| {
                let opens: Vec<_> = (0..4)
                    .map(|_| {
                        scope.spawn(|| {
                            start.wait();
                            MetadataDb::open_existing(dir.path()).map(|_| ())
                        })
                    })
                    .collect();
                for open in opens {
                    open.join().unwrap().unwrap();
                }
            });
            let db = MetadataDb::open_existing(dir.path()).unwrap();
            assert_eq!(MetadataDb::schema_version(db.conn_for_tests()).unwrap(), 8);
        }
    }

    #[test]
    fn a_v6_file_gains_the_column_but_keeps_its_stamp() {
        let dir = pre_v8_file(6);
        let db = MetadataDb::open_existing(dir.path()).unwrap();
        assert!(has_column(&db, "opening_key"));
        assert_eq!(MetadataDb::schema_version(db.conn_for_tests()).unwrap(), 6);
        drop(db);
        assert!(crate::metadata_rebuild::needs_rebuild(dir.path()).unwrap());
    }

    #[test]
    fn games_classified_with_other_opening_data_are_not_ready() {
        let dir = tempfile::tempdir().unwrap();
        let db = MetadataDb::open(dir.path()).unwrap();
        assert!(db.openings_ready().unwrap());
        db.conn_for_tests()
            .execute(
                "UPDATE db_settings SET value = 'an older data set' WHERE key = ?1",
                params![OPENINGS_CLASSIFIED_KEY],
            )
            .unwrap();
        assert!(!db.openings_ready().unwrap());
        // An empty database is classified whatever data it last saw.
        drop(db);
        assert!(MetadataDb::open_existing(dir.path()).unwrap().openings_ready().unwrap());
    }

    fn sample_tags() -> GameTags {
        GameTags {
            white: Some("Carlsen, Magnus".into()),
            black: Some("Nakamura, Hikaru".into()),
            white_elo: Some(2845),
            black_elo: Some(2768),
            event: Some("Tata Steel Chess".into()),
            site: Some("Wijk aan Zee".into()),
            date: Some(GameDate {
                year: Some(2023),
                month: Some(1),
                day: Some(14),
            }),
            round: Some("1".into()),
            result: Some(GameResult::WhiteWins),
        }
    }

    #[test]
    fn test_round_trip_all_fields() {
        let (_dir, mut db) = setup_db();
        db.append(0, &sample_tags(), 80).unwrap();
        let results = db.search(&MetadataQuery::default(), None).unwrap();
        assert_eq!(results, vec![CbdbGameId(0)]);
    }

    #[test]
    fn test_row_count_tracks_appends() {
        let (_dir, db) = setup_db();
        let count = || db.count_matching(&MetadataQuery::default(), None, &[]).unwrap();
        assert_eq!(count(), 0);
        db.append(0, &sample_tags(), 80).unwrap();
        assert_eq!(count(), 1);
        db.append(1, &sample_tags(), 80).unwrap();
        db.append(2, &sample_tags(), 80).unwrap();
        assert_eq!(count(), 3);
    }

    #[test]
    fn test_search_with_empty_candidates_returns_early() {
        let (_dir, mut db) = setup_db();
        db.append(0, &sample_tags(), 80).unwrap();

        let results = db.search(&MetadataQuery::default(), Some(&[])).unwrap();
        assert!(results.is_empty());
    }

    #[test]
    fn test_search_with_candidates() {
        let (_dir, mut db) = setup_db();
        db.append(0, &sample_tags(), 80).unwrap();
        db.append(1, &sample_tags(), 80).unwrap();
        db.append(2, &sample_tags(), 80).unwrap();

        let candidates = [CbdbGameId(0), CbdbGameId(2)];
        let results = db
            .search(&MetadataQuery::default(), Some(&candidates))
            .unwrap();
        assert_eq!(results, vec![CbdbGameId(0), CbdbGameId(2)]);
    }

    #[test]
    fn test_search_with_candidates_and_filter() {
        let (_dir, mut db) = setup_db();
        db.append(
            0,
            &GameTags {
                white: Some("Carlsen, Magnus".into()),
                ..Default::default()
            },
            0,
        )
        .unwrap();
        db.append(
            1,
            &GameTags {
                white: Some("Nakamura, Hikaru".into()),
                ..Default::default()
            },
            0,
        )
        .unwrap();

        let candidates = [CbdbGameId(0), CbdbGameId(1)];
        let query = MetadataQuery {
            white: Some("Carlsen, Magnus".into()),
            ..Default::default()
        };
        let results = db.search(&query, Some(&candidates)).unwrap();
        assert_eq!(results, vec![CbdbGameId(0)]);
    }

    #[test]
    fn test_search_by_round() {
        let (_dir, mut db) = setup_db();
        db.append(0, &sample_tags(), 80).unwrap();
        db.append(
            1,
            &GameTags {
                round: Some("2".into()),
                ..sample_tags()
            },
            80,
        )
        .unwrap();

        let query = MetadataQuery {
            round: Some("1".into()),
            ..Default::default()
        };
        assert_eq!(db.search(&query, None).unwrap(), vec![CbdbGameId(0)]);
    }

    #[test]
    fn test_search_with_large_candidate_set() {
        let (_dir, mut db) = setup_db();
        for i in 0..1001 {
            db.append(i, &GameTags::default(), 0).unwrap();
        }
        let candidates: Vec<CbdbGameId> = (0..1001).map(CbdbGameId).collect();
        let results = db
            .search(&MetadataQuery::default(), Some(&candidates))
            .unwrap();
        assert_eq!(results.len(), 1001);
    }

    #[test]
    fn test_list_players() {
        let (_dir, db) = setup_db();
        db.append(
            0,
            &GameTags {
                white: Some("Carlsen, Magnus".into()),
                black: Some("Nakamura, Hikaru".into()),
                event: Some("Tata Steel".into()),
                ..Default::default()
            },
            0,
        )
        .unwrap();
        db.append(
            1,
            &GameTags {
                white: Some("Nakamura, Hikaru".into()),
                black: Some("Carlsen, Magnus".into()),
                event: Some("Tata Steel".into()),
                ..Default::default()
            },
            0,
        )
        .unwrap();
        db.append(
            2,
            &GameTags {
                white: Some("".into()),
                black: Some("Nakamura, Hikaru".into()),
                ..Default::default()
            },
            0,
        )
        .unwrap();
        db.append(3, &GameTags::default(), 0).unwrap();

        let players = db.list_players().unwrap();
        assert_eq!(players.len(), 2);
        assert_eq!(players[0].name, "Carlsen, Magnus");
        assert_eq!(players[0].games, 2);
        assert_eq!(players[1].name, "Nakamura, Hikaru");
        assert_eq!(players[1].games, 3);
    }

    #[test]
    fn test_list_events() {
        let (_dir, db) = setup_db();
        db.append(
            0,
            &GameTags {
                event: Some("Tata Steel".into()),
                date: Some(GameDate {
                    year: Some(2023),
                    month: None,
                    day: None,
                }),
                ..Default::default()
            },
            0,
        )
        .unwrap();
        db.append(
            1,
            &GameTags {
                event: Some("Tata Steel".into()),
                date: Some(GameDate {
                    year: Some(2019),
                    month: None,
                    day: None,
                }),
                ..Default::default()
            },
            0,
        )
        .unwrap();
        db.append(
            2,
            &GameTags {
                event: Some("Norway Chess".into()),
                ..Default::default()
            },
            0,
        )
        .unwrap();
        db.append(3, &GameTags::default(), 0).unwrap();

        let events = db.list_events().unwrap();
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].name, "Norway Chess");
        assert_eq!(events[0].games, 1);
        assert_eq!(events[0].year_from, None);
        assert_eq!(events[0].year_to, None);
        assert_eq!(events[1].name, "Tata Steel");
        assert_eq!(events[1].games, 2);
        assert_eq!(events[1].year_from, Some(2019));
        assert_eq!(events[1].year_to, Some(2023));
    }

    #[test]
    fn test_open_migrates_deleted_column() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("metadata.db");
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch(
            "CREATE TABLE metadata (
                game_id    INTEGER PRIMARY KEY,
                white      TEXT,
                black      TEXT,
                white_elo  INTEGER,
                black_elo  INTEGER,
                event      TEXT,
                site       TEXT,
                date_year  INTEGER,
                date_month INTEGER,
                date_day   INTEGER,
                round      TEXT,
                result     INTEGER,
                moves      INTEGER NOT NULL DEFAULT 0
            );",
        )
        .unwrap();
        drop(conn);

        let db = MetadataDb::open(dir.path()).unwrap();
        let columns: Vec<String> = db
            .conn
            .prepare("PRAGMA table_info(metadata)")
            .unwrap()
            .query_map([], |row| row.get::<_, String>(1))
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap();
        assert!(columns.contains(&"deleted".to_string()));
        assert!(!db.is_deleted(0).unwrap());
    }

    #[test]
    fn test_soft_delete_and_restore() {
        let (_dir, db) = setup_db();
        db.append(0, &sample_tags(), 80).unwrap();
        db.append(1, &sample_tags(), 80).unwrap();

        db.soft_delete(0).unwrap();
        assert!(db.is_deleted(0).unwrap());
        assert!(!db.is_deleted(1).unwrap());
        assert_eq!(db.deleted_ids().unwrap(), HashSet::from([0]));

        let listed = db.list_all().unwrap();
        assert_eq!(listed.len(), 2);
        assert!(listed[0].deleted);
        assert!(!listed[1].deleted);

        db.restore(0).unwrap();
        assert!(!db.is_deleted(0).unwrap());
        assert!(db.deleted_ids().unwrap().is_empty());

        assert!(db.soft_delete(99).is_err());
        // Deleting twice is a no-op.
        db.soft_delete(0).unwrap();
        db.soft_delete(0).unwrap();
    }

    #[test]
    fn test_purge_renumbers_and_drops() {
        let (_dir, mut db) = setup_db();
        db.append(0, &sample_tags(), 10).unwrap();
        db.append(1, &sample_tags(), 20).unwrap();
        db.append(2, &sample_tags(), 30).unwrap();
        let ann = AnnotatedGame {
            initial_comment: None,
            initial_tags: Vec::new(),
            moves: vec![],
        };
        db.write_annotations(0, &ann).unwrap();
        db.write_annotations(2, &ann).unwrap();

        db.soft_delete(1).unwrap();
        let remap = HashMap::from([(0u32, 0u32), (2u32, 1u32)]);
        db.purge(&remap, None).unwrap();

        assert_eq!(
            db.count_matching(&MetadataQuery::default(), None, &[])
                .unwrap(),
            2
        );
        assert!(db.get_by_id(2).unwrap().is_none());
        assert!(db.get_by_id(0).unwrap().is_some());
        assert!(db.get_by_id(1).unwrap().is_some());
        // Old game 2's annotations followed it to new id 1.
        assert!(db.get_annotations(1).unwrap().is_some());
        // Everything is live again.
        assert!(db.deleted_ids().unwrap().is_empty());

        // Empty remap is a no-op when there are no survivors to renumber.
        db.purge(&HashMap::new(), None).unwrap();
        assert_eq!(
            db.count_matching(&MetadataQuery::default(), None, &[])
                .unwrap(),
            2
        );
    }

    /// Regression: purge used to bind one variable per surviving game in a
    /// `NOT IN (...)` clause, which breaks SQLite's 32766-variable limit
    /// (`SQLITE_MAX_VARIABLE_NUMBER`) on large databases. The purged set is
    /// now selected via the `deleted` flag, so no variable count depends on
    /// the database size.
    #[test]
    fn test_purge_beyond_sqlite_variable_limit() {
        let (_dir, mut db) = setup_db();
        let total = 33_000u32;
        {
            let tx = db.begin_transaction().unwrap();
            for id in 0..total {
                db.append(id, &sample_tags(), 10).unwrap();
            }
            tx.commit().unwrap();
        }

        let ann = AnnotatedGame {
            initial_comment: None,
            initial_tags: Vec::new(),
            moves: vec![],
        };
        db.write_annotations(0, &ann).unwrap();
        db.write_annotations(total - 1, &ann).unwrap();

        let deleted_start = total - 5;
        for id in deleted_start..total {
            db.soft_delete(id).unwrap();
        }

        // Every game except the soft-deleted ones survives with its id kept.
        let remap: HashMap<u32, u32> = (0..deleted_start).map(|id| (id, id)).collect();
        db.purge(&remap, None).unwrap();

        assert_eq!(
            db.count_matching(&MetadataQuery::default(), None, &[])
                .unwrap(),
            u64::from(deleted_start)
        );
        assert!(db.deleted_ids().unwrap().is_empty());
        // The purged games' annotations went with them; the survivor's stayed.
        assert!(db.get_annotations(deleted_start).unwrap().is_none());
        assert!(db.get_annotations(total - 1).unwrap().is_none());
        assert!(db.get_annotations(0).unwrap().is_some());
        assert!(db.get_by_id(deleted_start).unwrap().is_none());
        assert!(db.get_by_id(total - 1).unwrap().is_none());
        assert!(db.get_by_id(deleted_start - 1).unwrap().is_some());
    }

    fn tags_for(name: &str, year: u16, result: GameResult) -> GameTags {
        GameTags {
            white: Some(format!("Player {name}")),
            black: Some("Opponent".into()),
            event: Some(format!("Event {name}")),
            date: Some(GameDate {
                year: Some(year),
                month: None,
                day: None,
            }),
            result: Some(result),
            ..GameTags::default()
        }
    }

    fn seed_paged(db: &mut MetadataDb) {
        for i in 0..7u32 {
            let moves = ((i + 1) * 10) as u16;
            db.append(
                i,
                &tags_for(&i.to_string(), 2000 + i as u16, GameResult::Draw),
                moves,
            )
            .unwrap();
        }
        db.soft_delete(0).unwrap();
        db.soft_delete(6).unwrap();
    }

    #[test]
    fn test_page_rows_ordering_and_tiebreak() {
        let (_dir, mut db) = setup_db();
        seed_paged(&mut db);

        let query = MetadataQuery::default();
        // Same-year rows tie-break by game_id ascending.
        let (total, rows_asc) = db
            .page_rows(
                &query,
                None,
                ListParams {
                    sort: "date",
                    descending: false,
                    offset: 0,
                    limit: 100,
                    include_total: true,
                },
            )
            .unwrap();
        assert_eq!(total, 7);
        let ids_asc: Vec<u32> = rows_asc.iter().map(|g| g.id.0).collect();
        assert_eq!(ids_asc, vec![0, 1, 2, 3, 4, 5, 6]);

        let (_, rows_desc) = db
            .page_rows(
                &query,
                None,
                ListParams {
                    sort: "date",
                    descending: true,
                    offset: 0,
                    limit: 100,
                    include_total: true,
                },
            )
            .unwrap();
        let ids_desc: Vec<u32> = rows_desc.iter().map(|g| g.id.0).collect();
        assert_eq!(ids_desc, vec![6, 5, 4, 3, 2, 1, 0]);

        // Unknown sort column falls back to the date ordering.
        let (_, fallback) = db
            .page_rows(
                &query,
                None,
                ListParams {
                    sort: "nonsense",
                    descending: false,
                    offset: 0,
                    limit: 100,
                    include_total: true,
                },
            )
            .unwrap();
        let ids_fallback: Vec<u32> = fallback.iter().map(|g| g.id.0).collect();
        assert_eq!(ids_fallback, ids_asc);
    }

    #[test]
    fn test_page_rows_pagination_edges() {
        let (_dir, mut db) = setup_db();
        seed_paged(&mut db);
        let query = MetadataQuery::default();

        let (total, page1) = db
            .page_rows(
                &query,
                None,
                ListParams {
                    sort: "id",
                    descending: false,
                    offset: 0,
                    limit: 3,
                    include_total: true,
                },
            )
            .unwrap();
        assert_eq!(total, 7);
        let page1_ids: Vec<u32> = page1.iter().map(|g| g.id.0).collect();
        assert_eq!(page1_ids, vec![0, 1, 2]);

        let (_, page_last) = db
            .page_rows(
                &query,
                None,
                ListParams {
                    sort: "id",
                    descending: false,
                    offset: 6,
                    limit: 3,
                    include_total: true,
                },
            )
            .unwrap();
        assert_eq!(page_last.len(), 1);

        // Offset past the end yields no rows but keeps the total.
        let (total, empty) = db
            .page_rows(
                &query,
                None,
                ListParams {
                    sort: "id",
                    descending: false,
                    offset: 50,
                    limit: 3,
                    include_total: true,
                },
            )
            .unwrap();
        assert_eq!(total, 7);
        assert!(empty.is_empty());

        // Zero candidates short-circuits to an empty page set.
        let (total_c, rows_c) = db
            .page_rows(
                &query,
                Some(&[]),
                ListParams {
                    sort: "id",
                    descending: false,
                    offset: 0,
                    limit: 10,
                    include_total: true,
                },
            )
            .unwrap();
        assert_eq!((total_c, rows_c.len()), (0, 0));

        // Skipping the total still returns the correct rows.
        let (skipped, rows_no_total) = db
            .page_rows(
                &query,
                None,
                ListParams {
                    sort: "id",
                    descending: false,
                    offset: 3,
                    limit: 2,
                    include_total: false,
                },
            )
            .unwrap();
        assert_eq!(skipped, 0);
        let skipped_ids: Vec<u32> = rows_no_total.iter().map(|g| g.id.0).collect();
        assert_eq!(skipped_ids, vec![3, 4]);
    }

    #[test]
    fn test_page_rows_with_candidates_matches_plain() {
        let (_dir, mut db) = setup_db();
        seed_paged(&mut db);
        let query = MetadataQuery::default();

        let candidates: Vec<CbdbGameId> = [1u32, 6, 3].iter().copied().map(CbdbGameId).collect();
        let (total, rows) = db
            .page_rows(
                &query,
                Some(&candidates),
                ListParams {
                    sort: "date",
                    descending: false,
                    offset: 0,
                    limit: 10,
                    include_total: true,
                },
            )
            .unwrap();
        assert_eq!(total, 3);
        let ids: Vec<u32> = rows.iter().map(|g| g.id.0).collect();
        assert_eq!(ids, vec![1, 3, 6]);

        // Candidate paging respects offset/limit under the join too.
        let (total, rows_mid) = db
            .page_rows(
                &query,
                Some(&candidates),
                ListParams {
                    sort: "date",
                    descending: false,
                    offset: 1,
                    limit: 1,
                    include_total: true,
                },
            )
            .unwrap();
        assert_eq!(total, 3);
        assert_eq!(rows_mid[0].id.0, 3);

        // page_ids mirrors page_rows ordering.
        let (total_ids, ids_page) = db
            .page_ids(&query, Some(&candidates), "date", true, 0, 10)
            .unwrap();
        assert_eq!(total_ids, 3);
        let id_values: Vec<u32> = ids_page.iter().map(|id| id.0).collect();
        assert_eq!(id_values, vec![6, 3, 1]);
    }

    #[test]
    fn test_count_matching_and_matching_ids() {
        let (_dir, mut db) = setup_db();
        seed_paged(&mut db);
        let query = MetadataQuery::default();

        assert_eq!(db.count_matching(&query, None, &[]).unwrap(), 7);
        assert_eq!(db.count_matching(&query, Some(false), &[]).unwrap(), 5);
        assert_eq!(db.count_matching(&query, Some(true), &[]).unwrap(), 2);

        let excluded = vec![CbdbGameId(1), CbdbGameId(0)];
        assert_eq!(db.count_matching(&query, None, &excluded).unwrap(), 5);
        assert_eq!(
            db.count_matching(&query, Some(false), &excluded).unwrap(),
            4
        );

        let active = db.matching_ids(&query, true).unwrap();
        let active_ids: Vec<u32> = active.iter().map(|id| id.0).collect();
        assert_eq!(active_ids, vec![1, 2, 3, 4, 5]);

        let all = db.matching_ids(&query, false).unwrap();
        assert_eq!(all.len(), 7);

        assert_eq!(db.count_ids(&active, None).unwrap(), 5);
        assert_eq!(db.count_ids(&all, Some(true)).unwrap(), 2);
        assert_eq!(db.count_ids(&[], None).unwrap(), 0);
    }

    #[test]
    fn test_mark_matching_excluding() {
        let (_dir, mut db) = setup_db();
        seed_paged(&mut db);
        let query = MetadataQuery::default();

        // Delete all active games except 1 and 3.
        let changed = db
            .mark_matching_excluding(&query, true, &[CbdbGameId(1), CbdbGameId(3)])
            .unwrap();
        assert_eq!(changed, 3); // 2, 4, 5
        assert_eq!(db.count_matching(&query, Some(false), &[]).unwrap(), 2);

        // Re-running changes nothing extra (flag already matches).
        let again = db
            .mark_matching_excluding(&query, true, &[CbdbGameId(1), CbdbGameId(3)])
            .unwrap();
        assert_eq!(again, 0);

        // Restore everything except 2. Seed deletions 0 and 6 flip too, so
        // this restores 0, 4, 5, 6 while 1 and 3 were already active.
        let restored = db
            .mark_matching_excluding(&query, false, &[CbdbGameId(2)])
            .unwrap();
        assert_eq!(restored, 4);
        assert_eq!(db.count_matching(&query, Some(true), &[]).unwrap(), 1);
    }

    #[test]
    fn test_count_candidates() {
        let (_dir, mut db) = setup_db();
        seed_paged(&mut db);

        let candidates: Vec<CbdbGameId> = [0u32, 1, 6].iter().copied().map(CbdbGameId).collect();
        assert_eq!(db.count_candidates(&candidates, None).unwrap(), 3);
        assert_eq!(db.count_candidates(&candidates, Some(false)).unwrap(), 1);
        assert_eq!(db.count_candidates(&candidates, Some(true)).unwrap(), 2);
        assert_eq!(db.count_candidates(&[], None).unwrap(), 0);
    }
}
