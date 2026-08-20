use std::collections::{HashMap, HashSet};
use std::path::Path;

use rusqlite::{Connection, OpenFlags, OptionalExtension, params};

use crate::Result;
use crate::annotation::AnnotatedGame;
use crate::types::*;

/// SQLite's default bound parameter limit is 999.
/// We insert candidates in chunks below that limit to stay safe.
const CANDIDATE_BATCH_SIZE: usize = 900;

pub(crate) struct MetadataDb {
    conn: Connection,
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
    let result = result_int.and_then(|v| match v {
        1 => Some(GameResult::WhiteWins),
        2 => Some(GameResult::BlackWins),
        3 => Some(GameResult::Draw),
        _ => Some(GameResult::Unknown),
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
    })
}

fn push_like(
    sql: &mut String,
    params: &mut Vec<Box<dyn rusqlite::types::ToSql>>,
    column: &str,
    value: &str,
) {
    sql.push_str(&format!(" AND {} LIKE '%' || ? || '%'", column));
    params.push(Box::new(value.to_string()));
}

fn push_eq(
    sql: &mut String,
    params: &mut Vec<Box<dyn rusqlite::types::ToSql>>,
    column: &str,
    value: &str,
) {
    sql.push_str(&format!(" AND {} = ?", column));
    params.push(Box::new(value.to_string()));
}

fn build_where_clause(query: &MetadataQuery) -> (String, Vec<Box<dyn rusqlite::types::ToSql>>) {
    let mut sql = String::from("WHERE 1=1");
    let mut param_values: Vec<Box<dyn rusqlite::types::ToSql>> = Vec::new();

    if let Some(ref player) = query.player {
        match player.color {
            Some(Color::White) => push_eq(&mut sql, &mut param_values, "white", &player.name),
            Some(Color::Black) => push_eq(&mut sql, &mut param_values, "black", &player.name),
            None => {
                sql.push_str(" AND (white = ? OR black = ?)");
                param_values.push(Box::new(player.name.clone()));
                param_values.push(Box::new(player.name.clone()));
            }
        }
    }

    if let Some(ref white) = query.white {
        if query.ignore_colors {
            sql.push_str(" AND (white LIKE '%' || ? || '%' OR black LIKE '%' || ? || '%')");
            param_values.push(Box::new(white.clone()));
            param_values.push(Box::new(white.clone()));
        } else {
            push_like(&mut sql, &mut param_values, "white", white);
        }
    }

    if let Some(ref black) = query.black {
        if query.ignore_colors {
            sql.push_str(" AND (white LIKE '%' || ? || '%' OR black LIKE '%' || ? || '%')");
            param_values.push(Box::new(black.clone()));
            param_values.push(Box::new(black.clone()));
        } else {
            push_like(&mut sql, &mut param_values, "black", black);
        }
    }

    if let Some(ref range) = query.white_elo {
        if let Some(min) = range.min {
            sql.push_str(" AND white_elo >= ?");
            param_values.push(Box::new(min as i64));
        }
        if let Some(max) = range.max {
            sql.push_str(" AND white_elo <= ?");
            param_values.push(Box::new(max as i64));
        }
    }

    if let Some(ref range) = query.black_elo {
        if let Some(min) = range.min {
            sql.push_str(" AND black_elo >= ?");
            param_values.push(Box::new(min as i64));
        }
        if let Some(max) = range.max {
            sql.push_str(" AND black_elo <= ?");
            param_values.push(Box::new(max as i64));
        }
    }

    if let Some(ref range) = query.rating_diff {
        if range.min.is_some() || range.max.is_some() {
            sql.push_str(" AND white_elo IS NOT NULL AND black_elo IS NOT NULL");
            if let Some(min) = range.min {
                sql.push_str(" AND ABS(white_elo - black_elo) >= ?");
                param_values.push(Box::new(min as i64));
            }
            if let Some(max) = range.max {
                sql.push_str(" AND ABS(white_elo - black_elo) <= ?");
                param_values.push(Box::new(max as i64));
            }
        }
    }

    if let Some(ref event) = query.event {
        push_like(&mut sql, &mut param_values, "event", event);
    }

    if let Some(ref site) = query.site {
        push_like(&mut sql, &mut param_values, "site", site);
    }

    if let Some(ref range) = query.date {
        add_date_min_constraint(&range.min, &mut sql, &mut param_values);
        add_date_max_constraint(&range.max, &mut sql, &mut param_values);
    }

    if let Some(ref result) = query.result {
        let encoded = encode_result(&Some(*result));
        sql.push_str(" AND result = ?");
        param_values.push(Box::new(encoded.unwrap()));
    }

    if let Some(ref round) = query.round {
        push_like(&mut sql, &mut param_values, "round", round);
    }

    if let Some(ref range) = query.moves {
        if let Some(min) = range.min {
            sql.push_str(" AND moves >= ?");
            param_values.push(Box::new(min as i64));
        }
        if let Some(max) = range.max {
            sql.push_str(" AND moves <= ?");
            param_values.push(Box::new(max as i64));
        }
    }

    (sql, param_values)
}

impl MetadataDb {
    pub fn open(db_path: &Path) -> Result<Self> {
        let path = db_path.join("metadata.db");
        let conn = Connection::open(&path)?;
        conn.execute_batch("PRAGMA journal_mode=WAL; PRAGMA busy_timeout = 5000;")?;
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS metadata (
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
                moves      INTEGER NOT NULL DEFAULT 0,
                deleted    INTEGER NOT NULL DEFAULT 0
            );
            CREATE INDEX IF NOT EXISTS idx_metadata_white ON metadata(white);
            CREATE INDEX IF NOT EXISTS idx_metadata_black ON metadata(black);
            CREATE INDEX IF NOT EXISTS idx_metadata_event ON metadata(event);
            CREATE INDEX IF NOT EXISTS idx_metadata_white_elo ON metadata(white_elo);
            CREATE INDEX IF NOT EXISTS idx_metadata_black_elo ON metadata(black_elo);
            CREATE INDEX IF NOT EXISTS idx_metadata_date ON metadata(date_year, date_month, date_day);
            CREATE TABLE IF NOT EXISTS annotations (
                game_id  INTEGER PRIMARY KEY,
                tree     TEXT NOT NULL,
                FOREIGN KEY (game_id) REFERENCES metadata(game_id)
            );",
        )?;
        Self::migrate(&conn)?;
        Ok(Self { conn })
    }

    pub fn open_existing(db_path: &Path) -> Result<Self> {
        let path = db_path.join("metadata.db");
        let conn = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        conn.execute_batch("PRAGMA journal_mode=WAL; PRAGMA busy_timeout = 5000;")?;
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS metadata (
                game_id INTEGER PRIMARY KEY, white TEXT, black TEXT, white_elo INTEGER,
                black_elo INTEGER, event TEXT, site TEXT, date_year INTEGER,
                date_month INTEGER, date_day INTEGER, round TEXT, result INTEGER,
                moves INTEGER NOT NULL DEFAULT 0, deleted INTEGER NOT NULL DEFAULT 0
            );
            CREATE TABLE IF NOT EXISTS annotations (
                game_id INTEGER PRIMARY KEY, tree TEXT NOT NULL,
                FOREIGN KEY (game_id) REFERENCES metadata(game_id)
            );",
        )?;
        Self::migrate(&conn)?;
        Ok(Self { conn })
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
        Ok(())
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
        self.conn.execute_batch("PRAGMA optimize; VACUUM;")?;
        Ok(())
    }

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
                    result: result_int.and_then(|v| match v {
                        1 => Some(GameResult::WhiteWins),
                        2 => Some(GameResult::BlackWins),
                        3 => Some(GameResult::Draw),
                        _ => Some(GameResult::Unknown),
                    }),
                }))
            }
            None => Ok(None),
        }
    }

    pub fn write_annotations(&self, game_id: u32, annotations: &AnnotatedGame) -> Result<()> {
        let tree = serde_json::to_string(annotations)?;
        self.conn
            .prepare_cached(
                "INSERT OR REPLACE INTO annotations (game_id, tree) VALUES (?1, ?2)",
            )?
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
             DROP INDEX IF EXISTS idx_metadata_date;",
        )?;
        Ok(())
    }

    /// Recreates the metadata indexes after a bulk insert.
    pub fn recreate_import_indexes(&self) -> Result<()> {
        self.conn.execute_batch(
            "CREATE INDEX IF NOT EXISTS idx_metadata_white ON metadata(white);
             CREATE INDEX IF NOT EXISTS idx_metadata_black ON metadata(black);
             CREATE INDEX IF NOT EXISTS idx_metadata_event ON metadata(event);
             CREATE INDEX IF NOT EXISTS idx_metadata_white_elo ON metadata(white_elo);
             CREATE INDEX IF NOT EXISTS idx_metadata_black_elo ON metadata(black_elo);
             CREATE INDEX IF NOT EXISTS idx_metadata_date ON metadata(date_year, date_month, date_day);",
        )?;
        Ok(())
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
            Some(row) => {
                let tree: String = row.get(0)?;
                let annotated: AnnotatedGame = serde_json::from_str(&tree)?;
                Ok(Some(annotated))
            }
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

    /// Physically removes soft-deleted games and renumbers the survivors so
    /// ids stay contiguous, in a single transaction.
    ///
    /// `remap` maps old id -> new id for every game that survives; purged
    /// games are absent from it. Both the `metadata` and `annotations` tables
    /// are updated, and every surviving game is marked live again. Renumbering
    /// uses a two-phase negative-id staging pass so the integer primary key
    /// never collides mid-update.
    pub fn purge(&mut self, remap: &HashMap<u32, u32>) -> Result<()> {
        if remap.is_empty() {
            return Ok(());
        }

        let old_ids: Vec<i64> = remap.keys().map(|k| *k as i64).collect();
        let placeholders: Vec<String> = (0..old_ids.len()).map(|i| format!("?{}", i + 1)).collect();
        let in_clause = placeholders.join(", ");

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
                &format!("DELETE FROM annotations WHERE game_id NOT IN ({in_clause})"),
                rusqlite::params_from_iter(old_ids.iter()),
            )?;
            tx.execute(
                &format!("DELETE FROM metadata WHERE game_id NOT IN ({in_clause})"),
                rusqlite::params_from_iter(old_ids.iter()),
            )?;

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
            tx.commit()?;
            Ok(())
        })();

        let _ = self
            .conn
            .execute_batch(&format!("PRAGMA foreign_keys = {fk_before}"));
        result
    }

    pub fn purge_all(&mut self) -> Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM annotations", [])?;
        tx.execute("DELETE FROM metadata", [])?;
        tx.commit()?;
        Ok(())
    }

    pub fn search(
        &mut self,
        query: &MetadataQuery,
        candidates: Option<&[CbdbGameId]>,
    ) -> Result<Vec<CbdbGameId>> {
        let candidates = match candidates {
            Some(slice) if slice.is_empty() => return Ok(Vec::new()),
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

    pub fn search_listed(&mut self, query: &MetadataQuery) -> Result<Vec<ListedGame>> {
        let (where_clause, param_values) = build_where_clause(query);
        let sql = format!(
            "SELECT game_id, white, black, white_elo, black_elo, \
                    event, site, date_year, date_month, date_day, \
                    round, result, moves, deleted \
             FROM metadata {where_clause} ORDER BY game_id"
        );

        let param_refs: Vec<&dyn rusqlite::types::ToSql> =
            param_values.iter().map(|p| p.as_ref()).collect();
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(param_refs.as_slice(), |row| row_to_listed_game(row))?;

        let mut games = Vec::new();
        for row in rows {
            games.push(row?);
        }
        Ok(games)
    }

    pub fn list_by_ids(&self, ids: &[CbdbGameId]) -> Result<Vec<ListedGame>> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }

        let placeholders: Vec<String> = (0..ids.len()).map(|i| format!("?{}", i + 1)).collect();
        let sql = format!(
            "SELECT game_id, white, black, white_elo, black_elo, \
                    event, site, date_year, date_month, date_day, \
                    round, result, moves, deleted \
             FROM metadata WHERE game_id IN ({}) ORDER BY game_id",
            placeholders.join(", ")
        );

        let mut stmt = self.conn.prepare(&sql)?;
        let param_refs: Vec<&dyn rusqlite::types::ToSql> = ids
            .iter()
            .map(|id| &id.0 as &dyn rusqlite::types::ToSql)
            .collect();
        let rows = stmt.query_map(param_refs.as_slice(), |row| row_to_listed_game(row))?;

        let mut games = Vec::new();
        for row in rows {
            games.push(row?);
        }
        Ok(games)
    }

    pub fn len(&self) -> Result<u32> {
        let count: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM metadata", [], |row| row.get(0))?;
        Ok(count as u32)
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
                    round, result, moves, deleted
             FROM metadata ORDER BY game_id",
        )?;
        let rows = stmt.query_map([], |row| row_to_listed_game(row))?;
        let mut games = Vec::new();
        for row in rows {
            games.push(row?);
        }
        Ok(games)
    }
}

fn add_date_min_constraint(
    min: &Option<GameDate>,
    sql: &mut String,
    params: &mut Vec<Box<dyn rusqlite::types::ToSql>>,
) {
    let date = match min {
        Some(d) => d,
        None => return,
    };
    match (date.year, date.month, date.day) {
        (Some(y), None, None) => {
            sql.push_str(" AND date_year >= ?");
            params.push(Box::new(y as i64));
        }
        (Some(y), Some(m), None) => {
            sql.push_str(" AND (date_year > ? OR (date_year = ? AND date_month >= ?))");
            params.push(Box::new(y as i64));
            params.push(Box::new(y as i64));
            params.push(Box::new(m as i64));
        }
        (Some(y), Some(m), Some(d)) => {
            sql.push_str(
                " AND (date_year > ? OR (date_year = ? AND date_month > ?) OR (date_year = ? AND date_month = ? AND date_day >= ?))",
            );
            params.push(Box::new(y as i64));
            params.push(Box::new(y as i64));
            params.push(Box::new(m as i64));
            params.push(Box::new(y as i64));
            params.push(Box::new(m as i64));
            params.push(Box::new(d as i64));
        }
        _ => {}
    }
}

fn add_date_max_constraint(
    max: &Option<GameDate>,
    sql: &mut String,
    params: &mut Vec<Box<dyn rusqlite::types::ToSql>>,
) {
    let date = match max {
        Some(d) => d,
        None => return,
    };
    match (date.year, date.month, date.day) {
        (Some(y), None, None) => {
            sql.push_str(" AND date_year <= ?");
            params.push(Box::new(y as i64));
        }
        (Some(y), Some(m), None) => {
            sql.push_str(" AND (date_year < ? OR (date_year = ? AND date_month <= ?))");
            params.push(Box::new(y as i64));
            params.push(Box::new(y as i64));
            params.push(Box::new(m as i64));
        }
        (Some(y), Some(m), Some(d)) => {
            sql.push_str(
                " AND (date_year < ? OR (date_year = ? AND date_month < ?) OR (date_year = ? AND date_month = ? AND date_day <= ?))",
            );
            params.push(Box::new(y as i64));
            params.push(Box::new(y as i64));
            params.push(Box::new(m as i64));
            params.push(Box::new(y as i64));
            params.push(Box::new(m as i64));
            params.push(Box::new(d as i64));
        }
        _ => {}
    }
}

fn encode_result(result: &Option<GameResult>) -> Option<i64> {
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
        assert_eq!(db.len().unwrap(), 1);
        let results = db.search(&MetadataQuery::default(), None).unwrap();
        assert_eq!(results, vec![CbdbGameId(0)]);
    }

    #[test]
    fn test_search_by_white() {
        let (_dir, mut db) = setup_db();
        db.append(0, &sample_tags(), 80).unwrap();

        let query = MetadataQuery {
            white: Some("Carlsen, Magnus".into()),
            ..Default::default()
        };
        assert_eq!(db.search(&query, None).unwrap(), vec![CbdbGameId(0)]);

        let query = MetadataQuery {
            white: Some("No One".into()),
            ..Default::default()
        };
        assert!(db.search(&query, None).unwrap().is_empty());
    }

    #[test]
    fn test_search_by_player_color_agnostic() {
        let (_dir, mut db) = setup_db();
        db.append(0, &sample_tags(), 80).unwrap();

        let query = MetadataQuery {
            player: Some(PlayerFilter {
                name: "Carlsen, Magnus".into(),
                color: None,
            }),
            ..Default::default()
        };
        assert_eq!(db.search(&query, None).unwrap(), vec![CbdbGameId(0)]);

        let query = MetadataQuery {
            player: Some(PlayerFilter {
                name: "Nakamura, Hikaru".into(),
                color: None,
            }),
            ..Default::default()
        };
        assert_eq!(db.search(&query, None).unwrap(), vec![CbdbGameId(0)]);

        let query = MetadataQuery {
            player: Some(PlayerFilter {
                name: "No One".into(),
                color: None,
            }),
            ..Default::default()
        };
        assert!(db.search(&query, None).unwrap().is_empty());
    }

    #[test]
    fn test_search_by_player_with_color() {
        let (_dir, mut db) = setup_db();
        db.append(0, &sample_tags(), 80).unwrap();

        let query = MetadataQuery {
            player: Some(PlayerFilter {
                name: "Carlsen, Magnus".into(),
                color: Some(Color::White),
            }),
            ..Default::default()
        };
        assert_eq!(db.search(&query, None).unwrap(), vec![CbdbGameId(0)]);

        let query = MetadataQuery {
            player: Some(PlayerFilter {
                name: "Carlsen, Magnus".into(),
                color: Some(Color::Black),
            }),
            ..Default::default()
        };
        assert!(db.search(&query, None).unwrap().is_empty());
    }

    #[test]
    fn test_search_by_elo_range() {
        let (_dir, mut db) = setup_db();
        db.append(0, &sample_tags(), 80).unwrap();

        let query = MetadataQuery {
            white_elo: Some(RangeFilter {
                min: Some(2800),
                max: None,
            }),
            ..Default::default()
        };
        assert_eq!(db.search(&query, None).unwrap(), vec![CbdbGameId(0)]);

        let query = MetadataQuery {
            white_elo: Some(RangeFilter {
                min: Some(2850),
                max: None,
            }),
            ..Default::default()
        };
        assert!(db.search(&query, None).unwrap().is_empty());

        let query = MetadataQuery {
            black_elo: Some(RangeFilter {
                min: Some(2700),
                max: Some(2800),
            }),
            ..Default::default()
        };
        assert_eq!(db.search(&query, None).unwrap(), vec![CbdbGameId(0)]);
    }

    #[test]
    fn test_search_by_date_year_only() {
        let (_dir, mut db) = setup_db();
        db.append(0, &sample_tags(), 80).unwrap();

        let query = MetadataQuery {
            date: Some(RangeFilter {
                min: Some(GameDate {
                    year: Some(2023),
                    month: None,
                    day: None,
                }),
                max: None,
            }),
            ..Default::default()
        };
        assert_eq!(db.search(&query, None).unwrap(), vec![CbdbGameId(0)]);

        let query = MetadataQuery {
            date: Some(RangeFilter {
                min: Some(GameDate {
                    year: Some(2024),
                    month: None,
                    day: None,
                }),
                max: None,
            }),
            ..Default::default()
        };
        assert!(db.search(&query, None).unwrap().is_empty());
    }

    #[test]
    fn test_search_by_date_year_month() {
        let (_dir, mut db) = setup_db();
        db.append(0, &sample_tags(), 80).unwrap();

        let query = MetadataQuery {
            date: Some(RangeFilter {
                min: Some(GameDate {
                    year: Some(2023),
                    month: Some(1),
                    day: None,
                }),
                max: None,
            }),
            ..Default::default()
        };
        assert_eq!(db.search(&query, None).unwrap(), vec![CbdbGameId(0)]);
    }

    #[test]
    fn test_search_by_date_full_range() {
        let (_dir, mut db) = setup_db();
        db.append(0, &sample_tags(), 80).unwrap();

        let query = MetadataQuery {
            date: Some(RangeFilter {
                min: Some(GameDate {
                    year: Some(2023),
                    month: Some(1),
                    day: Some(1),
                }),
                max: Some(GameDate {
                    year: Some(2023),
                    month: Some(12),
                    day: Some(31),
                }),
            }),
            ..Default::default()
        };
        assert_eq!(db.search(&query, None).unwrap(), vec![CbdbGameId(0)]);
    }

    #[test]
    fn test_search_by_result() {
        let (_dir, mut db) = setup_db();
        db.append(0, &sample_tags(), 80).unwrap();

        let query = MetadataQuery {
            result: Some(GameResult::WhiteWins),
            ..Default::default()
        };
        assert_eq!(db.search(&query, None).unwrap(), vec![CbdbGameId(0)]);

        let query = MetadataQuery {
            result: Some(GameResult::Draw),
            ..Default::default()
        };
        assert!(db.search(&query, None).unwrap().is_empty());
    }

    #[test]
    fn test_search_by_event_and_site() {
        let (_dir, mut db) = setup_db();
        db.append(0, &sample_tags(), 80).unwrap();

        let query = MetadataQuery {
            event: Some("Tata Steel Chess".into()),
            site: Some("Wijk aan Zee".into()),
            ..Default::default()
        };
        assert_eq!(db.search(&query, None).unwrap(), vec![CbdbGameId(0)]);
    }

    #[test]
    fn test_search_multiple_filters_and_combination() {
        let (_dir, mut db) = setup_db();
        db.append(0, &sample_tags(), 80).unwrap();
        db.append(
            1,
            &GameTags {
                white: Some("Carlsen, Magnus".into()),
                black: Some("Nepomniachtchi, Ian".into()),
                white_elo: Some(2845),
                black_elo: Some(2795),
                event: Some("FIDE World Championship".into()),
                site: Some("Astana".into()),
                date: Some(GameDate {
                    year: Some(2023),
                    month: Some(4),
                    day: Some(30),
                }),
                round: Some("1".into()),
                result: Some(GameResult::Draw),
            },
            80,
        )
        .unwrap();

        let query = MetadataQuery {
            player: Some(PlayerFilter {
                name: "Carlsen, Magnus".into(),
                color: None,
            }),
            white_elo: Some(RangeFilter {
                min: Some(2800),
                max: None,
            }),
            ..Default::default()
        };
        assert_eq!(
            db.search(&query, None).unwrap(),
            vec![CbdbGameId(0), CbdbGameId(1)]
        );

        let query = MetadataQuery {
            player: Some(PlayerFilter {
                name: "Carlsen, Magnus".into(),
                color: None,
            }),
            result: Some(GameResult::WhiteWins),
            ..Default::default()
        };
        assert_eq!(db.search(&query, None).unwrap(), vec![CbdbGameId(0)]);
    }

    #[test]
    fn test_empty_query_returns_all() {
        let (_dir, mut db) = setup_db();
        db.append(0, &sample_tags(), 80).unwrap();
        db.append(1, &sample_tags(), 80).unwrap();

        let results = db.search(&MetadataQuery::default(), None).unwrap();
        assert_eq!(results.len(), 2);
    }

    #[test]
    fn test_no_match_returns_empty() {
        let (_dir, mut db) = setup_db();
        db.append(0, &sample_tags(), 80).unwrap();

        let query = MetadataQuery {
            white: Some("NonExistent".into()),
            ..Default::default()
        };
        assert!(db.search(&query, None).unwrap().is_empty());
    }

    #[test]
    fn test_len() {
        let (_dir, db) = setup_db();
        assert_eq!(db.len().unwrap(), 0);
        db.append(0, &sample_tags(), 80).unwrap();
        assert_eq!(db.len().unwrap(), 1);
        db.append(1, &sample_tags(), 80).unwrap();
        db.append(2, &sample_tags(), 80).unwrap();
        assert_eq!(db.len().unwrap(), 3);
    }

    #[test]
    fn test_date_with_partial_components() {
        let (_dir, mut db) = setup_db();

        let tags = GameTags {
            date: Some(GameDate {
                year: Some(2023),
                month: None,
                day: None,
            }),
            ..Default::default()
        };
        db.append(0, &tags, 0).unwrap();

        let tags = GameTags {
            date: None,
            ..Default::default()
        };
        db.append(1, &tags, 0).unwrap();

        let query = MetadataQuery {
            date: Some(RangeFilter {
                min: Some(GameDate {
                    year: Some(2023),
                    month: None,
                    day: None,
                }),
                max: None,
            }),
            ..Default::default()
        };
        assert_eq!(db.search(&query, None).unwrap(), vec![CbdbGameId(0)]);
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
    fn test_search_includes_deleted_flag() {
        let (_dir, mut db) = setup_db();
        db.append(0, &sample_tags(), 80).unwrap();
        db.append(1, &sample_tags(), 80).unwrap();
        db.soft_delete(1).unwrap();

        let by_player = db
            .search_listed(&MetadataQuery {
                player: Some(PlayerFilter {
                    name: "Carlsen, Magnus".into(),
                    color: None,
                }),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(by_player.len(), 2);
        assert!(!by_player[0].deleted);
        assert!(by_player[1].deleted);

        let by_ids = db.list_by_ids(&[CbdbGameId(0), CbdbGameId(1)]).unwrap();
        assert_eq!(by_ids[1].deleted, true);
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
        db.purge(&remap).unwrap();

        assert_eq!(db.len().unwrap(), 2);
        assert!(db.get_by_id(2).unwrap().is_none());
        assert!(db.get_by_id(0).unwrap().is_some());
        assert!(db.get_by_id(1).unwrap().is_some());
        // Old game 2's annotations followed it to new id 1.
        assert!(db.get_annotations(1).unwrap().is_some());
        // Everything is live again.
        assert!(db.deleted_ids().unwrap().is_empty());

        // Empty remap is a no-op when there are no survivors to renumber.
        db.purge(&HashMap::new()).unwrap();
        assert_eq!(db.len().unwrap(), 2);
    }
}
