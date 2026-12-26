//! Opening classification of stored games (schema v8): whether every game
//! has its `opening_key`, and the `classify-openings` maintenance task that
//! gives one to the games stored before v8.

use rayon::prelude::*;

use super::*;
use crate::ChessBrowserError;
use crate::openings::{MAX_PLIES, OpeningKey};
use crate::storage::GameRecord;

/// Games per batch: the unit of progress, cancellation and SQLite
/// transactions.
const CLASSIFY_BATCH: usize = 20_000;

impl Database {
    /// True when every game has its opening, classified with this build's
    /// opening data. Until then the games without one show no opening, and
    /// sorting or filtering by opening leaves them out; the
    /// `classify-openings` task ([`Self::classify_openings`]) fixes that.
    pub fn openings_ready(&self) -> Result<bool> {
        self.metadata_db.openings_ready()
    }

    /// Classifies every stored game's opening from its moves and marks the
    /// database ready (see [`Self::openings_ready`]), then builds the index
    /// that sorting and ECO filters use. Returns the number of games read.
    ///
    /// Games are read in id order and classified in parallel, a batch at a
    /// time; each batch commits in one SQLite transaction (see
    /// [`Self::backfill_book_start`] for why). A cancelled run keeps the
    /// batches it committed but never marks the database ready, so a retry
    /// classifies everything again.
    pub fn classify_openings(
        &self,
        cancel: Option<&AtomicBool>,
        mut on_progress: impl FnMut(u64, u64),
    ) -> Result<u64> {
        let total = self.storage.game_count()? as u64;
        let mut done = 0u64;
        let mut batch: Vec<GameRecord> = Vec::with_capacity(CLASSIFY_BATCH);
        on_progress(0, total);
        for record in self.storage.records(CbdbGameId(0), CbdbGameId(u32::MAX))? {
            batch.push(record?);
            if batch.len() == CLASSIFY_BATCH {
                check_cancelled(cancel)?;
                done += self.write_openings(&batch)?;
                batch.clear();
                on_progress(done, total);
            }
        }
        check_cancelled(cancel)?;
        done += self.write_openings(&batch)?;
        on_progress(done, total);
        self.metadata_db.mark_openings_classified()?;
        Ok(done)
    }

    /// Classifies one batch and writes its keys in one transaction.
    fn write_openings(&self, batch: &[GameRecord]) -> Result<u64> {
        let entries: Vec<(u32, Option<OpeningKey>)> = batch
            .par_iter()
            .map(|record| (record.id.0, record_opening(record)))
            .collect();
        let tx = self.metadata_db.begin_transaction()?;
        self.metadata_db.update_opening_keys(&entries)?;
        tx.commit()?;
        Ok(entries.len() as u64)
    }
}

/// A stored game's opening, as ingest classifies it. Replay stops at a move
/// that does not apply, keeping the classification so far.
fn record_opening(record: &GameRecord) -> Option<OpeningKey> {
    let mut board = record.start_board().ok()?;
    let plies = record.move_count().min(MAX_PLIES);
    let positions = std::iter::once(board.hash()).chain(
        (0..plies).map_while(|ply| record.apply(&mut board, ply).ok().map(|()| board.hash())),
    );
    crate::openings::classify_key(positions)
}

fn check_cancelled(cancel: Option<&AtomicBool>) -> Result<()> {
    if cancel.is_some_and(|flag| flag.load(Ordering::Relaxed)) {
        return Err(ChessBrowserError::Cancelled);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::annotation::AnnotatedMove;
    use crate::testutil::temp_db;
    use crate::types::{ListParams, RangeFilter};

    const NAJDORF: &str = "1. e4 c5 2. Nf3 d6 3. d4 cxd4 4. Nxd4 Nf6 5. Nc3 a6";
    const RUY_LOPEZ: &str = "1. e4 e5 2. Nf3 Nc6 3. Bb5";
    const QUEENS_GAMBIT: &str = "1. d4 d5 2. c4";

    fn ingest(db: &mut Database, db_path: &Path, games: &[(&str, &str)]) {
        let pgn: String = games
            .iter()
            .map(|(white, moves)| {
                format!("[White \"{white}\"]\n[Black \"B\"]\n[Result \"*\"]\n\n{moves} *\n\n")
            })
            .collect();
        let path = db_path.join("games.pgn");
        std::fs::write(&path, pgn).unwrap();
        let report = db.ingest_pgn(&path).unwrap();
        assert!(report.errors.is_empty(), "{:?}", report.errors);
    }

    /// `(white, opening name)` of every listed game, in list order.
    fn listing(
        db: &Database,
        query: &MetadataQuery,
        sort: &str,
    ) -> Vec<(String, Option<&'static str>)> {
        let params = ListParams {
            sort,
            descending: false,
            offset: 0,
            limit: 100,
            include_total: false,
        };
        let (_, games) = db.list_games_page(query, params).unwrap();
        games
            .into_iter()
            .map(|game| {
                let name = game.opening.and_then(OpeningKey::opening).map(|o| o.name);
                (game.white.unwrap_or_default(), name)
            })
            .collect()
    }

    fn whites(games: &[(String, Option<&'static str>)]) -> Vec<String> {
        games.iter().map(|(white, _)| white.clone()).collect()
    }

    /// Turns the database back into one from before v8: no keys, no marker,
    /// no index.
    fn forget_openings(db: &Database) {
        db.metadata_db
            .conn_for_tests()
            .execute_batch(
                "UPDATE metadata SET opening_key = NULL;
                 DROP INDEX idx_metadata_opening;",
            )
            .unwrap();
        db.metadata_db.clear_openings_classified().unwrap();
    }

    fn has_opening_index(db: &Database) -> bool {
        db.metadata_db
            .conn_for_tests()
            .query_row(
                "SELECT COUNT(*) FROM sqlite_schema WHERE name = 'idx_metadata_opening'",
                [],
                |row| row.get::<_, i64>(0),
            )
            .unwrap()
            == 1
    }

    #[test]
    fn imported_games_are_listed_sorted_and_filtered_by_opening() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();
        ingest(
            &mut db,
            &db_path,
            &[
                ("Ruy", RUY_LOPEZ),
                ("Najdorf", NAJDORF),
                ("None", ""),
                ("Gambit", QUEENS_GAMBIT),
            ],
        );
        assert!(db.openings_ready().unwrap());
        assert!(has_opening_index(&db));

        let all = MetadataQuery::default();
        assert_eq!(
            listing(&db, &all, "id"),
            vec![
                ("Ruy".into(), Some("Ruy Lopez")),
                (
                    "Najdorf".into(),
                    Some("Sicilian Defense: Najdorf Variation")
                ),
                ("None".into(), None),
                ("Gambit".into(), Some("Queen's Gambit")),
            ]
        );
        // B90, C60, D06; the game without an opening sorts first.
        assert_eq!(
            whites(&listing(&db, &all, "eco")),
            ["None", "Najdorf", "Ruy", "Gambit"]
        );
        assert_eq!(
            whites(&listing(&db, &all, "opening")),
            ["None", "Najdorf", "Ruy", "Gambit"]
        );

        let eco = |min: &str, max: &str| MetadataQuery {
            eco: Some(RangeFilter {
                min: crate::openings::parse_eco(min),
                max: crate::openings::parse_eco(max),
            }),
            ..MetadataQuery::default()
        };
        assert_eq!(
            whites(&listing(&db, &eco("C00", "E99"), "id")),
            ["Ruy", "Gambit"]
        );
        assert_eq!(whites(&listing(&db, &eco("B90", "B90"), "id")), ["Najdorf"]);
        let named = |pattern: &str| MetadataQuery {
            opening: Some(pattern.into()),
            ..MetadataQuery::default()
        };
        assert_eq!(whites(&listing(&db, &named("najdorf"), "id")), ["Najdorf"]);
        assert_eq!(whites(&listing(&db, &named("Defense"), "id")), ["Najdorf"]);
        assert!(listing(&db, &named("Benoni"), "id").is_empty());

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn classification_fills_in_games_from_before_v8() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();
        ingest(
            &mut db,
            &db_path,
            &[("Ruy", RUY_LOPEZ), ("Najdorf", NAJDORF), ("None", "")],
        );
        forget_openings(&db);
        assert!(!db.openings_ready().unwrap());
        let all = MetadataQuery::default();
        assert!(
            listing(&db, &all, "id")
                .iter()
                .all(|(_, name)| name.is_none())
        );

        let mut progress = Vec::new();
        let done = db
            .classify_openings(None, |done, total| progress.push((done, total)))
            .unwrap();
        assert_eq!(done, 3);
        assert_eq!(progress.first(), Some(&(0, 3)));
        assert_eq!(progress.last(), Some(&(3, 3)));
        assert!(db.openings_ready().unwrap());
        assert!(has_opening_index(&db));
        assert_eq!(
            listing(&db, &all, "id"),
            vec![
                ("Ruy".into(), Some("Ruy Lopez")),
                (
                    "Najdorf".into(),
                    Some("Sicilian Defense: Najdorf Variation")
                ),
                ("None".into(), None),
            ]
        );
        // Classified without a name is 0, not NULL: nothing is left to do.
        let unclassified: i64 = db
            .metadata_db
            .conn_for_tests()
            .query_row(
                "SELECT COUNT(*) FROM metadata WHERE opening_key IS NULL",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(unclassified, 0);

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn cancelled_classification_does_not_mark_the_database_ready() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();
        ingest(&mut db, &db_path, &[("Ruy", RUY_LOPEZ)]);
        forget_openings(&db);

        let cancel = AtomicBool::new(true);
        let err = db.classify_openings(Some(&cancel), |_, _| {}).unwrap_err();
        assert!(matches!(err, ChessBrowserError::Cancelled));
        assert!(!db.openings_ready().unwrap());
        assert!(!has_opening_index(&db));

        assert_eq!(db.classify_openings(None, |_, _| {}).unwrap(), 1);
        assert!(db.openings_ready().unwrap());

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn editing_the_moves_renames_the_opening() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();
        ingest(&mut db, &db_path, &[("Ruy", RUY_LOPEZ)]);

        let mv = |san: &str, uci: &str| AnnotatedMove {
            san: san.into(),
            uci: uci.into(),
            nags: vec![],
            comment: None,
            tags: vec![],
            variations: vec![],
        };
        let sicilian = crate::AnnotatedGame {
            initial_comment: None,
            initial_tags: Vec::new(),
            moves: vec![mv("e4", "e2e4"), mv("c5", "c7c5")],
        };
        let tags = db.get_game(CbdbGameId(0)).unwrap().unwrap().tags;
        db.save_game(CbdbGameId(0), &tags, &[], &sicilian).unwrap();
        let all = MetadataQuery::default();
        assert_eq!(
            listing(&db, &all, "id"),
            vec![("Ruy".into(), Some("Sicilian Defense"))]
        );

        let created = db
            .create_game(
                crate::metadata_db::STANDARD_START_FEN,
                &tags,
                &[],
                &sicilian,
            )
            .unwrap();
        assert_eq!(created, 1);
        assert_eq!(listing(&db, &all, "id")[1].1, Some("Sicilian Defense"));
        assert!(db.openings_ready().unwrap());

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn a_game_stored_without_a_key_marks_the_database_unclassified() {
        let db_path = temp_db();
        let db = Database::open(db_path.clone()).unwrap();
        assert!(db.openings_ready().unwrap());
        // What an older build writes into a v6 file it can still open.
        db.metadata_db.append(0, &GameTags::default(), 0).unwrap();
        assert!(!db.openings_ready().unwrap());

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }
}
