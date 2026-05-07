use std::path::Path;

use rusqlite::{params, Connection};

use crate::types::*;
use crate::Result;

/// SQLite's default bound parameter limit is 999.
/// We insert candidates in chunks below that limit to stay safe.
const CANDIDATE_BATCH_SIZE: usize = 900;

pub(crate) struct MetadataDb {
    conn: Connection,
}

impl MetadataDb {
    pub fn open(db_path: &Path) -> Result<Self> {
        let path = db_path.join("metadata.db");
        let conn = Connection::open(&path)?;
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
                result     INTEGER
            );
            CREATE INDEX IF NOT EXISTS idx_metadata_white ON metadata(white);
            CREATE INDEX IF NOT EXISTS idx_metadata_black ON metadata(black);
            CREATE INDEX IF NOT EXISTS idx_metadata_event ON metadata(event);
            CREATE INDEX IF NOT EXISTS idx_metadata_white_elo ON metadata(white_elo);
            CREATE INDEX IF NOT EXISTS idx_metadata_black_elo ON metadata(black_elo);
            CREATE INDEX IF NOT EXISTS idx_metadata_date ON metadata(date_year, date_month, date_day);",
        )?;
        Ok(Self { conn })
    }

    pub fn append(&self, game_id: u32, tags: &GameTags) -> Result<()> {
        let (date_year, date_month, date_day) = match &tags.date {
            Some(gd) => (
                gd.year.map(|v| v as i64),
                gd.month.map(|v| v as i64),
                gd.day.map(|v| v as i64),
            ),
            None => (None, None, None),
        };

        self.conn.execute(
            "INSERT INTO metadata (game_id, white, black, white_elo, black_elo, event, site, date_year, date_month, date_day, round, result)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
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
            ],
        )?;
        Ok(())
    }

    pub fn search(
        &self,
        query: &MetadataQuery,
        candidates: Option<&[GameId]>,
    ) -> Result<Vec<GameId>> {
        let candidates = match candidates {
            Some(slice) if slice.is_empty() => return Ok(Vec::new()),
            Some(slice) => slice,
            None => &[],
        };

        let use_temp_table = !candidates.is_empty();

        if use_temp_table {
            self.conn.execute_batch("BEGIN")?;
            self.conn.execute_batch(
                "CREATE TEMPORARY TABLE _candidates (game_id INTEGER PRIMARY KEY)",
            )?;
            for chunk in candidates.chunks(CANDIDATE_BATCH_SIZE) {
                let placeholders = (0..chunk.len()).map(|_| "(?)").collect::<Vec<_>>().join(", ");
                let sql = format!("INSERT INTO _candidates VALUES {placeholders}");
                self.conn.execute(
                    &sql,
                    rusqlite::params_from_iter(chunk.iter().map(|id| id.0 as i64)),
                )?;
            }
            self.conn.execute_batch("COMMIT")?;
        }

        let mut sql: String = if use_temp_table {
            "SELECT metadata.game_id FROM metadata \
             INNER JOIN _candidates c ON metadata.game_id = c.game_id \
             WHERE 1=1"
                .into()
        } else {
            "SELECT game_id FROM metadata WHERE 1=1".into()
        };
        let mut param_values: Vec<Box<dyn rusqlite::types::ToSql>> = Vec::new();

        if let Some(ref player) = query.player {
            match player.color {
                Some(Color::White) => {
                    sql.push_str(" AND white = ?");
                    param_values.push(Box::new(player.name.clone()));
                }
                Some(Color::Black) => {
                    sql.push_str(" AND black = ?");
                    param_values.push(Box::new(player.name.clone()));
                }
                None => {
                    sql.push_str(" AND (white = ? OR black = ?)");
                    param_values.push(Box::new(player.name.clone()));
                    param_values.push(Box::new(player.name.clone()));
                }
            }
        }

        if let Some(ref white) = query.white {
            sql.push_str(" AND white = ?");
            param_values.push(Box::new(white.clone()));
        }

        if let Some(ref black) = query.black {
            sql.push_str(" AND black = ?");
            param_values.push(Box::new(black.clone()));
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

        if let Some(ref event) = query.event {
            sql.push_str(" AND event = ?");
            param_values.push(Box::new(event.clone()));
        }

        if let Some(ref site) = query.site {
            sql.push_str(" AND site = ?");
            param_values.push(Box::new(site.clone()));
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
            sql.push_str(" AND round = ?");
            param_values.push(Box::new(round.clone()));
        }

        let param_refs: Vec<&dyn rusqlite::types::ToSql> =
            param_values.iter().map(|p| p.as_ref()).collect();
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(param_refs.as_slice(), |row| row.get::<_, i64>(0))?;

        let mut ids = Vec::new();
        for row in rows {
            ids.push(GameId(row? as u32));
        }

        if use_temp_table {
            self.conn
                .execute_batch("DROP TABLE IF EXISTS _candidates")?;
        }

        Ok(ids)
    }

    pub fn len(&self) -> Result<u32> {
        let count: i64 =
            self.conn
                .query_row("SELECT COUNT(*) FROM metadata", [], |row| row.get(0))?;
        Ok(count as u32)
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

    fn setup_db() -> (tempfile::TempDir, MetadataDb) {
        let dir = tempfile::tempdir().unwrap();
        let db = MetadataDb::open(dir.path()).unwrap();
        (dir, db)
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
        let (_dir, db) = setup_db();
        db.append(0, &sample_tags()).unwrap();
        assert_eq!(db.len().unwrap(), 1);
        let results = db.search(&MetadataQuery::default(), None).unwrap();
        assert_eq!(results, vec![GameId(0)]);
    }

    #[test]
    fn test_search_by_white() {
        let (_dir, db) = setup_db();
        db.append(0, &sample_tags()).unwrap();

        let query = MetadataQuery {
            white: Some("Carlsen, Magnus".into()),
            ..Default::default()
        };
        assert_eq!(db.search(&query, None).unwrap(), vec![GameId(0)]);

        let query = MetadataQuery {
            white: Some("No One".into()),
            ..Default::default()
        };
        assert!(db.search(&query, None).unwrap().is_empty());
    }

    #[test]
    fn test_search_by_player_color_agnostic() {
        let (_dir, db) = setup_db();
        db.append(0, &sample_tags()).unwrap();

        let query = MetadataQuery {
            player: Some(PlayerFilter {
                name: "Carlsen, Magnus".into(),
                color: None,
            }),
            ..Default::default()
        };
        assert_eq!(db.search(&query, None).unwrap(), vec![GameId(0)]);

        let query = MetadataQuery {
            player: Some(PlayerFilter {
                name: "Nakamura, Hikaru".into(),
                color: None,
            }),
            ..Default::default()
        };
        assert_eq!(db.search(&query, None).unwrap(), vec![GameId(0)]);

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
        let (_dir, db) = setup_db();
        db.append(0, &sample_tags()).unwrap();

        let query = MetadataQuery {
            player: Some(PlayerFilter {
                name: "Carlsen, Magnus".into(),
                color: Some(Color::White),
            }),
            ..Default::default()
        };
        assert_eq!(db.search(&query, None).unwrap(), vec![GameId(0)]);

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
        let (_dir, db) = setup_db();
        db.append(0, &sample_tags()).unwrap();

        let query = MetadataQuery {
            white_elo: Some(RangeFilter {
                min: Some(2800),
                max: None,
            }),
            ..Default::default()
        };
        assert_eq!(db.search(&query, None).unwrap(), vec![GameId(0)]);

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
        assert_eq!(db.search(&query, None).unwrap(), vec![GameId(0)]);
    }

    #[test]
    fn test_search_by_date_year_only() {
        let (_dir, db) = setup_db();
        db.append(0, &sample_tags()).unwrap();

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
        assert_eq!(db.search(&query, None).unwrap(), vec![GameId(0)]);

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
        let (_dir, db) = setup_db();
        db.append(0, &sample_tags()).unwrap();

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
        assert_eq!(db.search(&query, None).unwrap(), vec![GameId(0)]);
    }

    #[test]
    fn test_search_by_date_full_range() {
        let (_dir, db) = setup_db();
        db.append(0, &sample_tags()).unwrap();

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
        assert_eq!(db.search(&query, None).unwrap(), vec![GameId(0)]);
    }

    #[test]
    fn test_search_by_result() {
        let (_dir, db) = setup_db();
        db.append(0, &sample_tags()).unwrap();

        let query = MetadataQuery {
            result: Some(GameResult::WhiteWins),
            ..Default::default()
        };
        assert_eq!(db.search(&query, None).unwrap(), vec![GameId(0)]);

        let query = MetadataQuery {
            result: Some(GameResult::Draw),
            ..Default::default()
        };
        assert!(db.search(&query, None).unwrap().is_empty());
    }

    #[test]
    fn test_search_by_event_and_site() {
        let (_dir, db) = setup_db();
        db.append(0, &sample_tags()).unwrap();

        let query = MetadataQuery {
            event: Some("Tata Steel Chess".into()),
            site: Some("Wijk aan Zee".into()),
            ..Default::default()
        };
        assert_eq!(db.search(&query, None).unwrap(), vec![GameId(0)]);
    }

    #[test]
    fn test_search_multiple_filters_and_combination() {
        let (_dir, db) = setup_db();
        db.append(0, &sample_tags()).unwrap();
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
            vec![GameId(0), GameId(1)]
        );

        let query = MetadataQuery {
            player: Some(PlayerFilter {
                name: "Carlsen, Magnus".into(),
                color: None,
            }),
            result: Some(GameResult::WhiteWins),
            ..Default::default()
        };
        assert_eq!(db.search(&query, None).unwrap(), vec![GameId(0)]);
    }

    #[test]
    fn test_empty_query_returns_all() {
        let (_dir, db) = setup_db();
        db.append(0, &sample_tags()).unwrap();
        db.append(1, &sample_tags()).unwrap();

        let results = db.search(&MetadataQuery::default(), None).unwrap();
        assert_eq!(results.len(), 2);
    }

    #[test]
    fn test_no_match_returns_empty() {
        let (_dir, db) = setup_db();
        db.append(0, &sample_tags()).unwrap();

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
        db.append(0, &sample_tags()).unwrap();
        assert_eq!(db.len().unwrap(), 1);
        db.append(1, &sample_tags()).unwrap();
        db.append(2, &sample_tags()).unwrap();
        assert_eq!(db.len().unwrap(), 3);
    }

    #[test]
    fn test_date_with_partial_components() {
        let (_dir, db) = setup_db();

        let tags = GameTags {
            date: Some(GameDate {
                year: Some(2023),
                month: None,
                day: None,
            }),
            ..Default::default()
        };
        db.append(0, &tags).unwrap();

        let tags = GameTags {
            date: None,
            ..Default::default()
        };
        db.append(1, &tags).unwrap();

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
        assert_eq!(db.search(&query, None).unwrap(), vec![GameId(0)]);
    }

    #[test]
    fn test_search_with_empty_candidates_returns_early() {
        let (_dir, db) = setup_db();
        db.append(0, &sample_tags()).unwrap();

        let results = db.search(&MetadataQuery::default(), Some(&[])).unwrap();
        assert!(results.is_empty());
    }

    #[test]
    fn test_search_with_candidates() {
        let (_dir, db) = setup_db();
        db.append(0, &sample_tags()).unwrap();
        db.append(1, &sample_tags()).unwrap();
        db.append(2, &sample_tags()).unwrap();

        let candidates = [GameId(0), GameId(2)];
        let results = db.search(&MetadataQuery::default(), Some(&candidates)).unwrap();
        assert_eq!(results, vec![GameId(0), GameId(2)]);
    }

    #[test]
    fn test_search_with_candidates_and_filter() {
        let (_dir, db) = setup_db();
        db.append(
            0,
            &GameTags {
                white: Some("Carlsen, Magnus".into()),
                ..Default::default()
            },
        )
        .unwrap();
        db.append(
            1,
            &GameTags {
                white: Some("Nakamura, Hikaru".into()),
                ..Default::default()
            },
        )
        .unwrap();

        let candidates = [GameId(0), GameId(1)];
        let query = MetadataQuery {
            white: Some("Carlsen, Magnus".into()),
            ..Default::default()
        };
        let results = db.search(&query, Some(&candidates)).unwrap();
        assert_eq!(results, vec![GameId(0)]);
    }

    #[test]
    fn test_search_by_round() {
        let (_dir, db) = setup_db();
        db.append(0, &sample_tags()).unwrap();
        db.append(
            1,
            &GameTags {
                round: Some("2".into()),
                ..sample_tags()
            },
        )
        .unwrap();

        let query = MetadataQuery {
            round: Some("1".into()),
            ..Default::default()
        };
        assert_eq!(db.search(&query, None).unwrap(), vec![GameId(0)]);
    }

    #[test]
    fn test_search_with_large_candidate_set() {
        let (_dir, db) = setup_db();
        for i in 0..1001 {
            db.append(i, &GameTags::default()).unwrap();
        }
        let candidates: Vec<GameId> = (0..1001).map(GameId).collect();
        let results = db
            .search(&MetadataQuery::default(), Some(&candidates))
            .unwrap();
        assert_eq!(results.len(), 1001);
    }
}
