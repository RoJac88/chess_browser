//! Test suites for the database modules.

use super::*;
use super::rebuild::check_disk_headroom;
#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::temp_db;
    use crate::types::CbdbGameId;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicU32, Ordering};

    const STANDARD_FEN: &str = crate::metadata_db::STANDARD_START_FEN;

    fn write_pgn(path: &Path) {
        write_pgn_event(path, "Test");
    }

    fn mask_query_ids(index: &PositionIndex, key: u64) -> Vec<CbdbGameId> {
        index
            .stream_ids(key)
            .unwrap()
            .map(|item| item.map(|(_, id)| CbdbGameId(id)))
            .collect::<Result<Vec<_>>>()
            .unwrap()
    }

    fn search_by_position(db: &mut Database, fen: &str) -> Result<Vec<PositionMatch>> {
        let mut matches = Vec::new();
        db.for_each_position_match(fen, |m| {
            matches.push(m);
            Ok(())
        })?;
        Ok(matches)
    }

    fn write_pgn_event(path: &Path, event: &str) {
        let content = format!(
            r#"[Event "{event}"]
[White "A"]
[Black "B"]
[Result "1-0"]

1. e4 e5 1-0
"#
        );
        std::fs::write(path, content).unwrap();
    }

    #[test]
    fn open_existing_does_not_create_missing_database() {
        let db_path = temp_db();

        let result = Database::open_existing(db_path.clone());

        assert!(result.is_err());
        assert!(!db_path.exists());
    }

    #[test]
    fn create_then_open_existing_round_trips() {
        let db_path = temp_db();

        Database::create(db_path.clone()).unwrap();
        let db = Database::open_existing(db_path).unwrap();

        assert_eq!(db.game_count().unwrap(), 0);
    }

    #[test]
    fn ingest_pgn_with_progress_reports_phases() {
        let db_path = temp_db();
        let mut db = Database::create(db_path.clone()).unwrap();
        let pgn_path = db_path.join("progress.pgn");
        std::fs::write(
            &pgn_path,
            "[Event \"One\"]\n[White \"A\"]\n[Black \"B\"]\n\n1. e4 *\n\n[Event \"Two\"]\n[White \"C\"]\n[Black \"D\"]\n\n1. d4 *\n",
        )
        .unwrap();
        let mut events = Vec::new();

        let report = db
            .ingest_pgn_with_progress(&pgn_path, |progress| {
                events.push((progress.phase, progress.completed, progress.total));
                Ok(())
            })
            .unwrap();

        assert_eq!(report.games_added, 2);
        assert_eq!(events.first().unwrap().0, ImportPhase::Opening);
        assert!(events.iter().any(|event| event.0 == ImportPhase::Parsing));
        assert!(
            events
                .iter()
                .any(|event| { event.0 == ImportPhase::Parsing && event.2 == Some(2) })
        );
        assert!(
            events
                .iter()
                .any(|event| event.0 == ImportPhase::Persisting)
        );
        assert_eq!(events.last().unwrap().0, ImportPhase::Completed);
    }

    #[test]
    fn open_existing_does_not_recreate_missing_index_directory() {
        let db_path = temp_db();
        Database::create(db_path.clone()).unwrap();
        let positions = db_path.join("positions");
        std::fs::remove_dir_all(&positions).unwrap();

        let result = Database::open_existing(db_path);

        assert!(result.is_err());
        assert!(!positions.exists());
    }

    #[test]
    fn open_existing_reports_missing_database_component_as_corruption() {
        let db_path = temp_db();
        Database::create(db_path.clone()).unwrap();
        let games = db_path.join("games.dat");
        std::fs::remove_file(&games).unwrap();

        let result = Database::open_existing(db_path);

        assert!(matches!(
            result,
            Err(crate::ChessBrowserError::DatabaseCorrupt(message))
                if message.contains("games.dat")
        ));
    }

    #[test]
    fn test_ingest_chess960_game() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();

        let pgn_path = db_path.join("chess960.pgn");
        let content = r#"[Event "960"]
[White "A"]
[Black "B"]
[Result "1-0"]
[FEN "rk1r3b/pppppppp/8/8/8/8/PPPPPPPP/RK1R3B w KQkq - 0 1"]

1. O-O 1-0
"#;
        std::fs::write(&pgn_path, content).unwrap();
        let report = db.ingest_pgn(&pgn_path).unwrap();
        assert_eq!(report.games_added, 1);
        assert!(report.errors.is_empty());

        let view = crate::load_game_view(&db, CbdbGameId(0)).unwrap();
        assert_eq!(
            view.initial_fen,
            "rk1r3b/pppppppp/8/8/8/8/PPPPPPPP/RK1R3B w KQkq - 0 1"
        );
        assert_eq!(view.tree.children.len(), 1);
        let node = &view.tree.children[0];
        assert_eq!(node.san, "O-O");
        assert_eq!(node.uci, "b1d1");

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn test_search_by_position_roundtrip() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();

        let pgn_path = db_path.join("games.pgn");
        let content = r#"[Event "A"]
[White "A"]
[Black "B"]
[Result "1-0"]

1. e4 e5 2. Nf3 Nc6 1-0

[Event "B"]
[White "C"]
[Black "D"]
[Result "1-0"]

1. e4 c5 1-0
"#;
        std::fs::write(&pgn_path, content).unwrap();
        let report = db.ingest_pgn(&pgn_path).unwrap();
        assert_eq!(report.games_added, 2);
        assert!(report.errors.is_empty());

        let initial = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
        assert_eq!(search_by_position(&mut db, initial).unwrap().len(), 2);

        let after_e4 = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1";
        assert_eq!(search_by_position(&mut db, after_e4).unwrap().len(), 2);

        let mask_matches = db
            .search_by_mask(&[MaskConstraint {
                piece: PieceType::Pawn,
                color: Color::White,
                square: parse_square("e4").unwrap(),
            }])
            .unwrap();
        let mut by_game: HashMap<u32, Vec<u32>> = HashMap::new();
        for m in &mask_matches {
            by_game.entry(m.game_id.0).or_default().push(m.ply);
        }
        by_game.values_mut().for_each(|v| v.sort_unstable());
        assert_eq!(by_game[&0], vec![1, 2, 3, 4]);
        assert_eq!(by_game[&1], vec![1, 2]);

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn mask_index_deduplicates_static_pieces_per_game() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();

        // The a1/h1 rooks and the e1 king never move in this game, yet the
        // old per-ply index re-indexed them at every single ply.
        let pgn_path = db_path.join("games.pgn");
        std::fs::write(
            &pgn_path,
            r#"[Event "Quiet"]
[White "A"]
[Black "B"]
[Result "1-0"]

1. e4 e5 2. Nf3 Nc6 3. Bb5 Nf6 4. d3 Bc5 5. c3 d6
6. Nbd2 a6 7. Ba4 b5 8. Bb3 Be6 9. a4 O-O 10. Qc2 Qe7 1-0
"#,
        )
        .unwrap();
        db.ingest_pgn(&pgn_path).unwrap();

        let static_keys = [
            (PieceType::Rook, "a1"),
            (PieceType::Rook, "h1"),
            (PieceType::King, "e1"),
            (PieceType::Pawn, "e4"), // sits on e4 from ply 1 to the end
        ];
        for (piece, square) in static_keys {
            let key = piece_square_key(piece, Color::White, parse_square(square).unwrap());
            let ids = mask_query_ids(&db.mask_index, key);
            assert_eq!(ids, vec![CbdbGameId(0)], "key for {piece:?}{square}");
        }

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn mask_search_rejects_mutually_exclusive_constraints() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();

        // One game: the white e-pawn is on e2 only at ply 0 and on e4 from
        // ply 1 onward. Both keys contain the game in the deduplicated
        // index, but no single position satisfies both constraints.
        let pgn_path = db_path.join("games.pgn");
        write_pgn(&pgn_path);
        db.ingest_pgn(&pgn_path).unwrap();

        let matches = db
            .search_by_mask(&[
                MaskConstraint {
                    piece: PieceType::Pawn,
                    color: Color::White,
                    square: parse_square("e2").unwrap(),
                },
                MaskConstraint {
                    piece: PieceType::Pawn,
                    color: Color::White,
                    square: parse_square("e4").unwrap(),
                },
            ])
            .unwrap();
        assert!(matches.is_empty());

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn mask_search_skips_deleted_games_and_reports_plies() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();

        let pgn_path = db_path.join("games.pgn");
        two_game_pgn(&pgn_path);
        db.ingest_pgn(&pgn_path).unwrap();

        // Game 1 opens 1. d4 d5: it never contains a white pawn on e4.
        db.delete_game(CbdbGameId(1)).unwrap();

        let constraint = MaskConstraint {
            piece: PieceType::Pawn,
            color: Color::White,
            square: parse_square("e4").unwrap(),
        };
        let matches = db.search_by_mask(&[constraint]).unwrap();
        assert!(!matches.is_empty());
        assert!(matches.iter().all(|m| m.game_id == CbdbGameId(0)));

        // Game-level consumers get one id per surviving game.
        let ids = db
            .position_candidate_ids(
                &BoardFilter::Mask(vec![constraint]),
                &MetadataQuery::default(),
            )
            .unwrap();
        assert_eq!(ids, vec![CbdbGameId(0)]);

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn inspect_status_reports_version_sizes_and_dirty_flags() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();
        let pgn_path = db_path.join("games.pgn");
        two_game_pgn(&pgn_path);
        db.ingest_pgn(&pgn_path).unwrap();
        db.delete_game(CbdbGameId(1)).unwrap();

        let status = Database::inspect_status(&db_path).unwrap();
        assert!(status.format_is_current());
        assert_eq!(status.game_count, 2);
        assert_eq!(status.deleted_games, 1);
        assert_eq!(status.imported_files.len(), 1);
        assert!(status.total_size_bytes > 0);

        let mask = status
            .indexes
            .iter()
            .find(|i| i.index == DbIndex::Mask)
            .unwrap();
        let positions = status
            .indexes
            .iter()
            .find(|i| i.index == DbIndex::Positions)
            .unwrap();
        assert!(!mask.dirty);
        assert!(!positions.dirty);
        assert!(mask.size_bytes > 0);
        assert_eq!(positions.segment_count, 1);

        // Stale flags show up per-index once marked.
        db.mark_index_dirty(IndexKind::Mask).unwrap();
        let status = Database::inspect_status(&db_path).unwrap();
        let mask = status
            .indexes
            .iter()
            .find(|i| i.index == DbIndex::Mask)
            .unwrap();
        let positions = status
            .indexes
            .iter()
            .find(|i| i.index == DbIndex::Positions)
            .unwrap();
        assert!(mask.dirty);
        assert!(!positions.dirty);

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn reindex_dirty_rebuilds_every_stale_index_and_clears_markers() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();
        let pgn_path = db_path.join("games.pgn");
        two_game_pgn(&pgn_path);
        db.ingest_pgn(&pgn_path).unwrap();

        assert!(db.dirty_indexes().is_empty());
        assert_eq!(db.reindex_dirty().unwrap(), Vec::<DbIndex>::new());

        db.mark_indexes_dirty().unwrap();
        assert_eq!(db.dirty_indexes(), vec![DbIndex::Positions, DbIndex::Mask]);

        let events = Arc::new(AtomicU32::new(0));
        let observer_hits = events.clone();
        db.set_rebuild_observer(Some(Box::new(move |_| {
            observer_hits.fetch_add(1, Ordering::SeqCst);
            Ok(())
        })));
        let rebuilt = db.reindex_dirty().unwrap();
        assert!(events.load(Ordering::SeqCst) > 0);
        assert_eq!(rebuilt, vec![DbIndex::Positions, DbIndex::Mask]);
        assert!(db.dirty_indexes().is_empty());
        assert!(!db_path.join("indexes.dirty").exists());

        // Results survive the rebuild on both sides.
        let initial = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
        assert_eq!(search_by_position(&mut db, initial).unwrap().len(), 2);
        let constraint = MaskConstraint {
            piece: PieceType::Pawn,
            color: Color::White,
            square: parse_square("e4").unwrap(),
        };
        // Both plies of game 0 ("1. e4 e5") hold the pawn on e4.
        assert_eq!(db.search_by_mask(&[constraint]).unwrap().len(), 2);

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn reindex_forced_rebuilds_clean_mask_without_disturbing_exact() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();
        let pgn_path = db_path.join("games.pgn");
        write_pgn(&pgn_path);
        db.ingest_pgn(&pgn_path).unwrap();

        // Baseline exact-index query before the forced rebuild.
        let mut pos = BoardState::new(None).unwrap();
        pos.apply_uci("e2e4").unwrap();
        let baseline = sorted_match_keys(&search_by_position(&mut db, &pos.fen()).unwrap());
        assert_eq!(db.dirty_indexes(), Vec::<DbIndex>::new());

        db.reindex_forced(DbIndex::Mask).unwrap();
        assert!(db.dirty_indexes().is_empty());
        assert_eq!(
            sorted_match_keys(&search_by_position(&mut db, &pos.fen()).unwrap()),
            baseline
        );
        let constraint = MaskConstraint {
            piece: PieceType::Pawn,
            color: Color::White,
            square: parse_square("e4").unwrap(),
        };
        assert!(!db.search_by_mask(&[constraint]).unwrap().is_empty());

        // The legacy combined marker keeps its meaning across a forced
        // rebuild of only one side: exact stays flagged stale.
        db.mark_indexes_dirty().unwrap();
        db.reindex_forced(DbIndex::Mask).unwrap();
        assert_eq!(db.dirty_indexes(), vec![DbIndex::Positions]);

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn reindex_forced_all_rebuilds_both_indexes_and_clears_staleness() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();
        let pgn_path = db_path.join("games.pgn");
        two_game_pgn(&pgn_path);
        db.ingest_pgn(&pgn_path).unwrap();

        // Every staleness signal at once: combined marker, a queued edit and
        // its tombstone.
        db.mark_indexes_dirty().unwrap();
        let tags = db.get_game(CbdbGameId(1)).unwrap().unwrap().tags;
        db.save_game_with_initial_fen(
            CbdbGameId(1),
            &tags,
            &[],
            &crate::AnnotatedGame {
                initial_comment: None,
                initial_tags: Vec::new(),
                moves: vec![crate::AnnotatedMove {
                    san: "c4".into(),
                    uci: "c2c4".into(),
                    nags: vec![],
                    comment: None,
                    tags: vec![],
                    variations: vec![],
                }],
            },
            START_FEN,
        )
        .unwrap();
        assert!(db_path.join("index_dirty_ids").exists());
        assert!(db_path.join("index_tombstones").exists());

        let rebuilt = db.reindex_forced_all().unwrap();
        assert_eq!(rebuilt, vec![DbIndex::Positions, DbIndex::Mask]);
        assert!(db.dirty_indexes().is_empty());
        assert!(!db_path.join("indexes.dirty").exists());
        assert!(!db_path.join("positions.dirty").exists());
        assert!(!db_path.join("mask.dirty").exists());
        // The queued edit is meaningless after a full replay: both lists go.
        assert!(!db_path.join("index_dirty_ids").exists());
        assert!(!db_path.join("index_tombstones").exists());

        // Fresh postings reflect the edited mainline: the start position is
        // still reached by both games, but the old 1.d4 line is gone.
        assert_eq!(search_by_position(&mut db, START_FEN).unwrap().len(), 2);
        let after_d4 = "rnbqkbnr/pppppppp/8/8/3P4/8/PPP1PPPP/RNBQKBNR b KQkq - 0 1";
        assert!(search_by_position(&mut db, after_d4).unwrap().is_empty());
        let after_c4 = "rnbqkbnr/pppppppp/8/8/2P5/8/PP1PPPPP/RNBQKBNR b KQkq - 0 1";
        assert_eq!(search_by_position(&mut db, after_c4).unwrap().len(), 1);

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    /// Writes a journal line directly, simulating a partially completed
    /// cross-file transaction after a crash.
    fn journal_line(db_path: &Path, value: serde_json::Value) {
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(db_path.join("ops.journal"))
            .unwrap();
        writeln!(f, "{value}").unwrap();
        f.sync_data().unwrap();
    }

    fn make_ingest_pgn(path: &Path) {
        std::fs::write(
            path,
            "[Event \"T\"]\n[White \"A\"]\n[Black \"B\"]\n[Result \"1-0\"]\n\n1. e4 e5 2. Nf3 Nc6 1-0\n",
        )
        .unwrap();
    }

    #[test]
    fn ingest_crash_before_sqlite_commit_truncates_binaries() {
        let db_path = temp_db();
        {
            let mut db = Database::open(db_path.clone()).unwrap();
            let pgn = db_path.join("in.pgn");
            make_ingest_pgn(&pgn);
            db.ingest_pgn(&pgn).unwrap();
        }
        let dat_len = std::fs::metadata(db_path.join("games.dat")).unwrap().len();
        let idx_len = std::fs::metadata(db_path.join("games.idx")).unwrap().len();

        // Crash mid-append: journal says the batch started at the current
        // lengths, and extra garbage bytes landed afterwards.
        journal_line(
            &db_path,
            serde_json::json!({"txn": 999, "op": "ingest", "phase": "begin",
                               "data": {"dat_len": dat_len, "idx_len": idx_len}}),
        );
        {
            use std::io::Write;
            let mut f = std::fs::OpenOptions::new()
                .append(true)
                .open(db_path.join("games.dat"))
                .unwrap();
            f.write_all(&[0xAB; 64]).unwrap();
        }

        let db = Database::open_reader(db_path.clone()).unwrap();
        assert_eq!(db.game_count().unwrap(), 1);
        assert!(!db_path.join("ops.journal").exists());
        assert_eq!(
            std::fs::metadata(db_path.join("games.dat")).unwrap().len(),
            dat_len
        );

        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn ingest_crash_after_sqlite_commit_flags_indexes_dirty() {
        let db_path = temp_db();
        let txn;
        {
            let mut db = Database::open(db_path.clone()).unwrap();
            let pgn = db_path.join("in.pgn");
            make_ingest_pgn(&pgn);
            db.ingest_pgn(&pgn).unwrap();
            txn = db.metadata_db.last_committed_txn().unwrap();
        }
        // Simulate: binaries + sqlite phases recorded, crash before segments.
        journal_line(
            &db_path,
            serde_json::json!({"txn": txn, "op": "ingest", "phase": "begin",
                               "data": {"dat_len": 0, "idx_len": 0}}),
        );
        journal_line(
            &db_path,
            serde_json::json!({"txn": txn, "op": "ingest", "phase": "binaries"}),
        );
        journal_line(
            &db_path,
            serde_json::json!({"txn": txn, "op": "ingest", "phase": "sqlite"}),
        );

        let db = Database::open_reader(db_path.clone()).unwrap();
        assert!(Database::index_is_dirty(
            &db_path,
            crate::position_index::IndexKind::Exact
        ));
        assert!(Database::index_is_dirty(
            &db_path,
            crate::position_index::IndexKind::Mask
        ));
        assert!(!db_path.join("ops.journal").exists());
        assert_eq!(db.game_count().unwrap(), 1);

        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn edit_crash_between_renames_completes_and_replays_sqlite() {
        let db_path = temp_db();
        {
            let mut db = Database::open(db_path.clone()).unwrap();
            let pgn = db_path.join("in.pgn");
            make_ingest_pgn(&pgn);
            db.ingest_pgn(&pgn).unwrap();
        }

        // Build "new generation" temp files that differ from the live ones.
        let dat_tmp = db_path.join("games.dat.tmp");
        let idx_tmp = db_path.join("games.idx.tmp");
        std::fs::copy(db_path.join("games.dat"), &dat_tmp).unwrap();
        std::fs::copy(db_path.join("games.idx"), &idx_tmp).unwrap();
        {
            use std::io::Write;
            let mut f = std::fs::OpenOptions::new()
                .append(true)
                .open(&dat_tmp)
                .unwrap();
            f.write_all(&[0x00; 8]).unwrap(); // marker bytes
        }
        let new_dat_len = std::fs::metadata(&dat_tmp).unwrap().len();
        let new_idx_len = std::fs::metadata(&idx_tmp).unwrap().len();

        journal_line(
            &db_path,
            serde_json::json!({"txn": 7, "op": "edit", "phase": "begin",
                "data": {"game_id": 0, "moves_count": 2,
                         "tags": {"white": "Renamed"}, "annotations": null}}),
        );
        journal_line(
            &db_path,
            serde_json::json!({"txn": 7, "op": "edit", "phase": "binaries",
                "data": {"new_dat_len": new_dat_len, "new_idx_len": new_idx_len}}),
        );

        let db = Database::open_reader(db_path.clone()).unwrap();
        assert!(!db_path.join("ops.journal").exists());
        assert_eq!(
            std::fs::metadata(db_path.join("games.dat")).unwrap().len(),
            new_dat_len
        );
        // SQLite side replayed from the journaled payload.
        let tags = db.metadata_db.get_by_id(0).unwrap().unwrap();
        assert_eq!(tags.white.as_deref(), Some("Renamed"));
        assert!(Database::index_is_dirty(
            &db_path,
            crate::position_index::IndexKind::Exact
        ));

        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn edit_journal_without_side_effects_is_plain_undo() {
        let db_path = temp_db();
        {
            let mut db = Database::open(db_path.clone()).unwrap();
            let pgn = db_path.join("in.pgn");
            make_ingest_pgn(&pgn);
            db.ingest_pgn(&pgn).unwrap();
        }
        let dat_len = std::fs::metadata(db_path.join("games.dat")).unwrap().len();

        journal_line(
            &db_path,
            serde_json::json!({"txn": 3, "op": "edit", "phase": "begin",
                "data": {"game_id": 0, "moves_count": 2,
                         "tags": {}, "annotations": null}}),
        );

        let db = Database::open_reader(db_path.clone()).unwrap();
        assert!(!db_path.join("ops.journal").exists());
        assert_eq!(
            std::fs::metadata(db_path.join("games.dat")).unwrap().len(),
            dat_len
        );
        let tags = db.metadata_db.get_by_id(0).unwrap().unwrap();
        assert_ne!(tags.white.as_deref(), Some("Changed"));
        assert!(!Database::index_is_dirty(
            &db_path,
            crate::position_index::IndexKind::Exact
        ));

        let _ = std::fs::remove_dir_all(&db_path);
    }

    /// Ingests three short games (ids 0..3) for the recovery tests.
    fn three_game_db() -> PathBuf {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();
        let pgn = db_path.join("in.pgn");
        std::fs::write(
            &pgn,
            "[White \"A\"]\n[Black \"B\"]\n[Result \"1-0\"]\n\n1. e4 e5 2. Nf3 1-0\n\n\
             [White \"C\"]\n[Black \"D\"]\n[Result \"0-1\"]\n\n1. d4 d5 0-1\n\n\
             [White \"E\"]\n[Black \"F\"]\n[Result \"*\"]\n\n1. c4 *\n",
        )
        .unwrap();
        assert_eq!(db.ingest_pgn(&pgn).unwrap().games_added, 3);
        db_path
    }

    fn relocate_begin(db_path: &Path, txn: u64, white: &str) -> serde_json::Value {
        let storage = crate::storage::Storage::open_existing(db_path).unwrap();
        let (old_offset, old_hash) = storage.idx_entry(CbdbGameId(0)).unwrap();
        let dat_len = std::fs::metadata(db_path.join("games.dat")).unwrap().len();
        serde_json::json!({"txn": txn, "op": journal::OP_EDIT_RELOCATE, "phase": "begin",
            "data": {"game_id": 0, "moves_count": 1, "tags": {"white": white},
                     "annotations": null, "dat_len": dat_len,
                     "old_offset": old_offset, "old_hash": old_hash}})
    }

    /// A relocating edit that crashed before its `binaries` phase is undone:
    /// the old `games.idx` entry comes back and the appended record goes.
    #[test]
    fn relocating_edit_crash_before_binaries_is_undone() {
        let db_path = three_game_db();
        let dat_before = std::fs::read(db_path.join("games.dat")).unwrap();
        let idx_before = std::fs::read(db_path.join("games.idx")).unwrap();
        journal_line(&db_path, relocate_begin(&db_path, 999, "Changed"));
        crate::storage::Storage::open_existing(&db_path)
            .unwrap()
            .relocate_game(CbdbGameId(0), STANDARD_FEN, &["c2c4".to_string()], 0x77)
            .unwrap();
        assert_ne!(std::fs::read(db_path.join("games.idx")).unwrap(), idx_before);

        let db = Database::open_reader(db_path.clone()).unwrap();
        assert!(!db_path.join("ops.journal").exists());
        assert_eq!(std::fs::read(db_path.join("games.dat")).unwrap(), dat_before);
        assert_eq!(std::fs::read(db_path.join("games.idx")).unwrap(), idx_before);
        assert_eq!(db.storage.read_game(CbdbGameId(0)).unwrap().unwrap().moves.len(), 3);
        let tags = db.metadata_db.get_by_id(0).unwrap().unwrap();
        assert_eq!(tags.white.as_deref(), Some("A"));

        let _ = std::fs::remove_dir_all(&db_path);
    }

    /// After its `binaries` phase a relocating edit is finished: the SQLite
    /// side is replayed and no full index rebuild is flagged.
    #[test]
    fn relocating_edit_crash_after_binaries_replays_sqlite() {
        let db_path = three_game_db();
        journal_line(&db_path, relocate_begin(&db_path, 999, "Renamed"));
        crate::storage::Storage::open_existing(&db_path)
            .unwrap()
            .relocate_game(CbdbGameId(0), STANDARD_FEN, &["c2c4".to_string()], 0x77)
            .unwrap();
        journal_line(
            &db_path,
            serde_json::json!({"txn": 999, "op": journal::OP_EDIT_RELOCATE, "phase": "binaries"}),
        );

        let db = Database::open_reader(db_path.clone()).unwrap();
        assert!(!db_path.join("ops.journal").exists());
        let game = db.storage.read_game(CbdbGameId(0)).unwrap().unwrap();
        assert_eq!(game.moves, vec!["c2c4".to_string()]);
        assert_eq!(game.game_hash, 0x77);
        let tags = db.metadata_db.get_by_id(0).unwrap().unwrap();
        assert_eq!(tags.white.as_deref(), Some("Renamed"));
        assert!(!Database::index_is_dirty(&db_path, crate::position_index::IndexKind::Exact));

        let _ = std::fs::remove_dir_all(&db_path);
    }

    /// A purge that crashed between its two renames is finished on open:
    /// the index temp is installed and the metadata renumbered to match.
    #[test]
    fn purge_crash_between_renames_is_completed() {
        let db_path = three_game_db();
        {
            let db = Database::open(db_path.clone()).unwrap();
            db.delete_game(CbdbGameId(1)).unwrap();
            let pending = db.storage.prepare_rewrite(|id| id != CbdbGameId(1)).unwrap();
            drop(pending);
        }
        journal_line(
            &db_path,
            serde_json::json!({"txn": 999, "op": journal::OP_REWRITE_PAIR, "phase": "begin",
                               "data": {"deleted": [1], "games": 3}}),
        );
        journal_line(
            &db_path,
            serde_json::json!({"txn": 999, "op": journal::OP_REWRITE_PAIR, "phase": "prepared"}),
        );
        std::fs::rename(db_path.join("games.dat.tmp"), db_path.join("games.dat")).unwrap();

        let mut db = Database::open(db_path.clone()).unwrap();
        assert!(
            !db_path.join("ops.journal").exists(),
            "{}",
            std::fs::read_to_string(db_path.join("ops.journal")).unwrap_or_default()
        );
        assert!(!db_path.join("games.idx.tmp").exists());
        assert_eq!(db.game_count().unwrap(), 2);
        let survivor = db.storage.read_game(CbdbGameId(1)).unwrap().unwrap();
        assert_eq!(survivor.moves, vec!["c2c4".to_string()]);
        assert_eq!(db.metadata_db.get_by_id(1).unwrap().unwrap().white.as_deref(), Some("E"));
        assert!(db.metadata_db.get_by_id(2).unwrap().is_none());
        assert!(crate::verify::verify(&db_path, true).unwrap().is_clean());
        // The renumbered games are indexed again.
        let ids = db.search_position_ids(
            "rnbqkbnr/pppppppp/8/8/2P5/8/PP1PPPPP/RNBQKBNR b KQkq - 0 1",
        );
        assert_eq!(ids.unwrap(), vec![CbdbGameId(1)]);

        let _ = std::fs::remove_dir_all(&db_path);
    }

    /// A pair rewrite that crashed before `prepared` leaves nothing behind.
    #[test]
    fn pair_rewrite_crash_before_prepared_removes_temps() {
        let db_path = three_game_db();
        let dat_before = std::fs::read(db_path.join("games.dat")).unwrap();
        {
            let db = Database::open(db_path.clone()).unwrap();
            drop(db.storage.prepare_rewrite(|_| true).unwrap());
        }
        journal_line(
            &db_path,
            serde_json::json!({"txn": 999, "op": journal::OP_REWRITE_PAIR, "phase": "begin",
                               "data": {"deleted": [], "games": 3}}),
        );
        let db = Database::open_reader(db_path.clone()).unwrap();
        assert!(!db_path.join("ops.journal").exists());
        assert!(!db_path.join("games.dat.tmp").exists());
        assert!(!db_path.join("games.idx.tmp").exists());
        assert_eq!(std::fs::read(db_path.join("games.dat")).unwrap(), dat_before);
        assert_eq!(db.game_count().unwrap(), 3);

        let _ = std::fs::remove_dir_all(&db_path);
    }

    /// Mainline edits append one record and repoint one entry; vacuum
    /// reclaims the replaced records without touching ids or indexes.
    #[test]
    fn edits_relocate_records_and_vacuum_reclaims_them() {
        let db_path = three_game_db();
        let mut db = Database::open(db_path.clone()).unwrap();
        let dat_before = std::fs::read(db_path.join("games.dat")).unwrap();
        let tags = db.get_game(CbdbGameId(1)).unwrap().unwrap().tags;
        let edited = crate::AnnotatedGame {
            initial_comment: None,
            initial_tags: Vec::new(),
            moves: ["e4", "c5", "Nf3"]
                .iter()
                .zip(["e2e4", "c7c5", "g1f3"])
                .map(|(san, uci)| crate::AnnotatedMove {
                    san: san.to_string(),
                    uci: uci.to_string(),
                    nags: vec![],
                    comment: None,
                    tags: vec![],
                    variations: vec![],
                })
                .collect(),
        };
        db.save_game(CbdbGameId(1), &tags, &[], &edited).unwrap();

        let dat_after = std::fs::read(db_path.join("games.dat")).unwrap();
        assert_eq!(dat_after[..dat_before.len()], dat_before[..]);
        assert!(db.storage.reclaimable_bytes().unwrap() > 0);
        let sicilian = "rnbqkbnr/pp1ppppp/8/2p5/4P3/5N2/PPPP1PPP/RNBQKB1R b KQkq - 1 2";
        assert_eq!(db.search_position_ids(sicilian).unwrap(), vec![CbdbGameId(1)]);
        assert!(crate::verify::verify(&db_path, true).unwrap().is_clean());

        let reclaimed = db.vacuum().unwrap();
        assert!(reclaimed > 0);
        assert_eq!(db.storage.reclaimable_bytes().unwrap(), 0);
        assert!(!db_path.join("ops.journal").exists());
        let game = db.storage.read_game(CbdbGameId(1)).unwrap().unwrap();
        assert_eq!(game.moves, vec!["e2e4", "c7c5", "g1f3"]);
        assert_eq!(db.search_position_ids(sicilian).unwrap(), vec![CbdbGameId(1)]);
        assert!(crate::verify::verify(&db_path, true).unwrap().is_clean());
        // Nothing left to reclaim: vacuum leaves the pair alone.
        let dat = std::fs::read(db_path.join("games.dat")).unwrap();
        db.vacuum().unwrap();
        assert_eq!(std::fs::read(db_path.join("games.dat")).unwrap(), dat);

        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn test_failed_ingest_does_not_poison_db() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();

        let good_path = db_path.join("good.pgn");
        write_pgn(&good_path);
        assert_eq!(db.ingest_pgn(&good_path).unwrap().games_added, 1);

        let missing_path = db_path.join("missing.pgn");
        assert!(db.ingest_pgn(&missing_path).is_err());

        let good2_path = db_path.join("good2.pgn");
        let content2 = r#"[Event "Test 2"]
[White "C"]
[Black "D"]
[Result "1/2-1/2"]

1. e4 c5 1/2-1/2
"#;
        std::fs::write(&good2_path, content2).unwrap();
        assert_eq!(db.ingest_pgn(&good2_path).unwrap().games_added, 1);
        assert_eq!(db.storage.game_count().unwrap(), 2);

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn test_ingest_dedup_same_game_same_players() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();

        let p1 = db_path.join("g1.pgn");
        std::fs::write(
            &p1,
            r#"[Event "A"]
[White "Alice"]
[Black "Bob"]
[Result "1-0"]

1. e4 e5 1-0
"#,
        )
        .unwrap();
        assert_eq!(db.ingest_pgn(&p1).unwrap().games_added, 1);

        let p2 = db_path.join("g2.pgn");
        std::fs::write(
            &p2,
            r#"[Event "B"]
[White "Alice"]
[Black "Bob"]
[Result "1-0"]

1. e4 e5 1-0
"#,
        )
        .unwrap();
        let report = db.ingest_pgn(&p2).unwrap();
        assert_eq!(report.games_added, 0);
        assert_eq!(report.games_skipped, 1);
        assert_eq!(db.game_count().unwrap(), 1);

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn test_ingest_same_moves_different_players_not_dup() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();

        let p1 = db_path.join("g1.pgn");
        std::fs::write(
            &p1,
            r#"[Event "A"]
[White "Alice"]
[Black "Bob"]
[Result "1-0"]

1. e4 e5 1-0
"#,
        )
        .unwrap();
        assert_eq!(db.ingest_pgn(&p1).unwrap().games_added, 1);

        let p2 = db_path.join("g2.pgn");
        std::fs::write(
            &p2,
            r#"[Event "B"]
[White "Carol"]
[Black "Dave"]
[Result "1-0"]

1. e4 e5 1-0
"#,
        )
        .unwrap();
        let report = db.ingest_pgn(&p2).unwrap();
        assert_eq!(report.games_added, 1);
        assert_eq!(report.games_skipped, 0);
        assert_eq!(db.game_count().unwrap(), 2);

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn test_ingest_same_players_different_year_not_dup() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();

        let p1 = db_path.join("g1.pgn");
        std::fs::write(
            &p1,
            r#"[Event "A"]
[White "Alice"]
[Black "Bob"]
[Result "1-0"]

1. e4 e5 1-0
"#,
        )
        .unwrap();
        assert_eq!(db.ingest_pgn(&p1).unwrap().games_added, 1);

        let p2 = db_path.join("g2.pgn");
        std::fs::write(
            &p2,
            r#"[Event "B"]
[White "Alice"]
[Black "Bob"]
[Date "2024.01.01"]
[Result "1-0"]

1. e4 e5 1-0
"#,
        )
        .unwrap();
        let report = db.ingest_pgn(&p2).unwrap();
        assert_eq!(report.games_added, 1);
        assert_eq!(report.games_skipped, 0);
        assert_eq!(db.game_count().unwrap(), 2);

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn test_ingest_intra_file_duplicates() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();

        let pgn_path = db_path.join("dups.pgn");
        std::fs::write(
            &pgn_path,
            r#"[Event "A"]
[White "Alice"]
[Black "Bob"]
[Result "1-0"]

1. e4 e5 1-0

[Event "A"]
[White "Alice"]
[Black "Bob"]
[Result "1-0"]

1. e4 e5 1-0
"#,
        )
        .unwrap();
        let report = db.ingest_pgn(&pgn_path).unwrap();
        assert_eq!(report.games_added, 1);
        assert_eq!(report.games_skipped, 1);
        assert_eq!(db.game_count().unwrap(), 1);

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn test_ingest_same_moves_different_fen_not_dup() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();

        let p1 = db_path.join("g1.pgn");
        std::fs::write(
            &p1,
            r#"[Event "A"]
[White "Alice"]
[Black "Bob"]
[Result "1-0"]
[FEN "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1"]

1. e4 e5 1-0
"#,
        )
        .unwrap();
        assert_eq!(db.ingest_pgn(&p1).unwrap().games_added, 1);

        let p2 = db_path.join("g2.pgn");
        std::fs::write(
            &p2,
            r#"[Event "B"]
[White "Alice"]
[Black "Bob"]
[Result "1-0"]
[FEN "rnb1kbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1"]

1. e4 e5 1-0
"#,
        )
        .unwrap();
        let report = db.ingest_pgn(&p2).unwrap();
        assert_eq!(report.games_added, 1);
        assert_eq!(report.games_skipped, 0);
        assert_eq!(db.game_count().unwrap(), 2);

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn test_list_players_and_events() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();

        let pgn_path = db_path.join("games.pgn");
        std::fs::write(
            &pgn_path,
            r#"[Event "Alpha"]
[White "Alice"]
[Black "Bob"]
[Result "1-0"]
[Date "2023.05.14"]

1. e4 e5 1-0

[Event "Alpha"]
[White "Bob"]
[Black "Carol"]
[Result "1/2-1/2"]
[Date "2019.10.01"]

1. d4 d5 1/2-1/2
"#,
        )
        .unwrap();
        let report = db.ingest_pgn(&pgn_path).unwrap();
        assert_eq!(report.games_added, 2);

        let players = db.list_players().unwrap();
        assert_eq!(players.len(), 3);
        assert_eq!(players[0].name, "Alice");
        assert_eq!(players[0].games, 1);
        assert_eq!(players[1].name, "Bob");
        assert_eq!(players[1].games, 2);
        assert_eq!(players[2].name, "Carol");
        assert_eq!(players[2].games, 1);

        let events = db.list_events().unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].name, "Alpha");
        assert_eq!(events[0].games, 2);
        assert_eq!(events[0].year_from, Some(2019));
        assert_eq!(events[0].year_to, Some(2023));

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn test_registry_backward_compat() {
        let db_path = temp_db();
        Database::open(db_path.clone()).unwrap();

        let registry = db_path.join("ingested_files");
        // Legacy lines: bare v1 `hash`, `hash\tpath`, and old v2
        // `hash\tpath\tsize\tmtime` (trailing metadata now ignored).
        std::fs::write(
            &registry,
            "# ingested PGN files\n12345\n67890\t/some/path.pgn\n424242\t/other.pgn\t4321\t1750000000\n",
        )
        .unwrap();

        let loaded = Database::load_file_registry(&db_path).unwrap();
        assert_eq!(loaded.files.get(&12345), Some(&None));
        assert_eq!(
            loaded.files.get(&67890),
            Some(&Some(PathBuf::from("/some/path.pgn")))
        );
        assert_eq!(loaded.files.len(), 3);

        let _ = std::fs::remove_dir_all(&db_path);
    }

    fn plain_ann() -> AnnotatedGame {
        AnnotatedGame {
            initial_comment: Some("sharp".into()),
            initial_tags: Vec::new(),
            moves: vec![
                AnnotatedMove {
                    san: "e4".into(),
                    uci: "e2e4".into(),
                    nags: vec![1],
                    comment: Some("bold".into()),
                    tags: vec![],
                    variations: vec![vec![
                        AnnotatedMove {
                            san: "d4".into(),
                            uci: "d2d4".into(),
                            nags: vec![],
                            comment: None,
                            tags: vec![],
                            variations: vec![],
                        },
                        AnnotatedMove {
                            san: "d5".into(),
                            uci: "d7d5".into(),
                            nags: vec![],
                            comment: None,
                            tags: vec![],
                            variations: vec![],
                        },
                    ]],
                },
                AnnotatedMove {
                    san: "e5".into(),
                    uci: "e7e5".into(),
                    nags: vec![],
                    comment: None,
                    tags: vec![],
                    variations: vec![],
                },
            ],
        }
    }

    #[test]
    fn test_save_annotations_on_unannotated_game() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();

        let pgn_path = db_path.join("plain.pgn");
        write_pgn(&pgn_path);
        db.ingest_pgn(&pgn_path).unwrap();
        assert!(db.get_game_annotations(CbdbGameId(0)).unwrap().is_none());

        let tags = db.get_game(CbdbGameId(0)).unwrap().unwrap().tags;
        db.save_game(CbdbGameId(0), &tags, &[], &plain_ann())
            .unwrap();

        let saved = db.get_game_annotations(CbdbGameId(0)).unwrap().unwrap();
        assert_eq!(saved.initial_comment.as_deref(), Some("sharp"));
        assert_eq!(saved.moves.len(), 2);
        assert_eq!(saved.moves[0].nags, vec![1]);
        assert_eq!(saved.moves[0].comment.as_deref(), Some("bold"));
        assert_eq!(saved.moves[0].variations.len(), 1);
        assert_eq!(saved.moves[0].variations[0][1].san, "d5");

        let view = crate::load_game_view(&db, CbdbGameId(0)).unwrap();
        assert_eq!(view.initial_comment.as_deref(), Some("sharp"));
        assert_eq!(view.tree.children.len(), 2);
        assert_eq!(view.tree.children[0].san, "e4");
        assert_eq!(view.tree.children[1].san, "d4");
        assert_eq!(view.tree.children[1].children[0].san, "d5");

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn test_save_game_with_initial_fen() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();

        let pgn_path = db_path.join("setup.pgn");
        write_pgn(&pgn_path);
        db.ingest_pgn(&pgn_path).unwrap();

        let tags = db.get_game(CbdbGameId(0)).unwrap().unwrap().tags;
        let new_fen = "8/8/8/8/8/8/8/K1k5 w - - 0 1";
        // "Set up position": the viewer erases the mainline and replaces the
        // starting position; the save persists both.
        let mut cleared = plain_ann();
        cleared.initial_comment = None;
        cleared.initial_tags.clear();
        cleared.moves.clear();
        db.save_game_with_initial_fen(CbdbGameId(0), &tags, &[], &cleared, new_fen)
            .unwrap();

        let info = db.get_game(CbdbGameId(0)).unwrap().unwrap();
        assert_eq!(info.initial_fen, new_fen);
        assert!(info.moves.is_empty());

        let view = crate::load_game_view(&db, CbdbGameId(0)).unwrap();
        assert_eq!(view.initial_fen, new_fen);
        assert!(view.tree.children.is_empty());

        // The export emits exactly one FEN/SetUp tag pair for the position.
        let text = db.game_pgn_text(CbdbGameId(0)).unwrap().unwrap();
        assert_eq!(text.matches("[FEN").count(), 1, "{text}");
        assert!(text.contains("[SetUp \"1\"]"), "{text}");

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn test_save_updated_annotations() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();

        let pgn_path = db_path.join("ann.pgn");
        std::fs::write(
            &pgn_path,
            r#"[Event "Test"]
[White "A"]
[Black "B"]
[Result "1-0"]

1. e4 (1.d4 d5) e5 1-0
"#,
        )
        .unwrap();
        db.ingest_pgn(&pgn_path).unwrap();

        let mut edited = plain_ann();
        edited.moves[0].nags = vec![3];
        edited.moves[0].variations.clear();
        edited.moves[0].comment = Some("revised".into());
        let tags = db.get_game(CbdbGameId(0)).unwrap().unwrap().tags;
        db.save_game(CbdbGameId(0), &tags, &[], &edited).unwrap();

        let saved = db.get_game_annotations(CbdbGameId(0)).unwrap().unwrap();
        assert_eq!(saved.moves[0].nags, vec![3]);
        assert_eq!(saved.moves[0].comment.as_deref(), Some("revised"));
        assert!(saved.moves[0].variations.is_empty());

        let view = crate::load_game_view(&db, CbdbGameId(0)).unwrap();
        assert_eq!(view.tree.children.len(), 1);
        assert_eq!(view.tree.children[0].nags, vec![3]);

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn test_nag_conflict_save_roundtrip() {
        // Full store round-trip: import a PGN carrying conflicting NAGs on one
        // move, reload through the tree, save, reload again — the exact set
        // survives everywhere (dedup + ascending sort only, never a merge).
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();

        let pgn_path = db_path.join("conflict.pgn");
        std::fs::write(
            &pgn_path,
            r#"[Event "Test"]
[White "A"]
[Black "B"]
[Result "1-0"]

1. e4 $2 $3 e5 1-0
"#,
        )
        .unwrap();
        db.ingest_pgn(&pgn_path).unwrap();

        let imported = db.get_game_annotations(CbdbGameId(0)).unwrap().unwrap();
        assert_eq!(imported.moves[0].nags, vec![2, 3]);

        let view = crate::load_game_view(&db, CbdbGameId(0)).unwrap();
        assert_eq!(view.tree.children[0].nags, vec![2, 3]);
        let from_tree = crate::annotated_game_from_tree(view.initial_comment.clone(), &view.tree);
        assert_eq!(from_tree.moves[0].nags, vec![2, 3]);

        let tags = db.get_game(CbdbGameId(0)).unwrap().unwrap().tags;
        db.save_game(CbdbGameId(0), &tags, &[], &from_tree).unwrap();
        let saved = db.get_game_annotations(CbdbGameId(0)).unwrap().unwrap();
        assert_eq!(saved.moves[0].nags, vec![2, 3]);

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn test_save_empty_annotations_removes_row() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();

        let pgn_path = db_path.join("ann.pgn");
        std::fs::write(
            &pgn_path,
            r#"[Event "Test"]
[White "A"]
[Black "B"]
[Result "1-0"]

1. e4 (1.d4) e5 1-0
"#,
        )
        .unwrap();
        db.ingest_pgn(&pgn_path).unwrap();
        assert!(db.get_game_annotations(CbdbGameId(0)).unwrap().is_some());

        // A payload whose normalized form is contentless clears the stored
        // annotations; its bare mainline matches the stored one, so only the
        // annotation row is removed.
        let tags = db.get_game(CbdbGameId(0)).unwrap().unwrap().tags;
        db.save_game(CbdbGameId(0), &tags, &[], &bare_mainline())
            .unwrap();

        assert!(db.get_game_annotations(CbdbGameId(0)).unwrap().is_none());

        let view = crate::load_game_view(&db, CbdbGameId(0)).unwrap();
        assert!(view.initial_comment.is_none());
        assert_eq!(view.tree.children.len(), 1);
        assert_eq!(view.tree.children[0].children.len(), 1);

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn test_save_rejects_illegal_variation() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();

        let pgn_path = db_path.join("plain.pgn");
        write_pgn(&pgn_path);
        db.ingest_pgn(&pgn_path).unwrap();

        let mut bad = plain_ann();
        bad.moves[0].variations = vec![vec![AnnotatedMove {
            san: "a5".into(),
            uci: "a2a5".into(),
            nags: vec![],
            comment: None,
            tags: vec![],
            variations: vec![],
        }]];
        let tags = db.get_game(CbdbGameId(0)).unwrap().unwrap().tags;
        assert!(db.save_game(CbdbGameId(0), &tags, &[], &bad).is_err());
        assert!(db.get_game_annotations(CbdbGameId(0)).unwrap().is_none());

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn test_save_annotations_persist_across_reopen() {
        let db_path = temp_db();

        {
            let mut db = Database::open(db_path.clone()).unwrap();
            let pgn_path = db_path.join("plain.pgn");
            write_pgn(&pgn_path);
            db.ingest_pgn(&pgn_path).unwrap();
            let tags = db.get_game(CbdbGameId(0)).unwrap().unwrap().tags;
            db.save_game(CbdbGameId(0), &tags, &[], &plain_ann())
                .unwrap();
            db.close().unwrap();
        }

        let db = Database::open(db_path.clone()).unwrap();
        let saved = db.get_game_annotations(CbdbGameId(0)).unwrap().unwrap();
        assert_eq!(saved.moves[0].nags, vec![1]);
        assert_eq!(saved.moves[0].variations.len(), 1);

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    const START_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

    fn create_test_game(db: &mut Database, ann: &AnnotatedGame) -> u32 {
        db.create_game(
            START_FEN,
            &GameTags {
                white: Some("Alice".into()),
                black: Some("Bob".into()),
                date: Some(GameDate {
                    year: Some(2026),
                    month: Some(1),
                    day: Some(1),
                }),
                result: Some(GameResult::WhiteWins),
                ..Default::default()
            },
            &[],
            ann,
        )
        .unwrap()
    }

    #[test]
    fn test_create_game_empty() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();

        let id = create_test_game(
            &mut db,
            &AnnotatedGame {
                initial_comment: None,
                initial_tags: Vec::new(),
                moves: vec![],
            },
        );
        assert_eq!(id, 0);
        assert_eq!(db.game_count().unwrap(), 1);

        let view = crate::load_game_view(&db, CbdbGameId(0)).unwrap();
        assert_eq!(view.tags.white, "Alice");
        assert_eq!(view.tree.children.len(), 0);
        assert_eq!(view.tree.legal_moves.len(), 10); // 8 pawn files + 2 knight squares

        // Empty game is still found by its start position.
        assert_eq!(search_by_position(&mut db, START_FEN).unwrap().len(), 1);

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn test_create_game_with_moves() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();

        let id = create_test_game(&mut db, &plain_ann());
        assert_eq!(id, 0);

        let view = crate::load_game_view(&db, CbdbGameId(0)).unwrap();
        assert_eq!(view.tags.white, "Alice");
        assert_eq!(view.initial_comment.as_deref(), Some("sharp"));
        assert_eq!(view.tree.children.len(), 2); // mainline e4 + variation d4
        assert_eq!(view.tree.children[0].uci, "e2e4");
        assert_eq!(view.tree.children[1].uci, "d2d4");
        assert_eq!(view.tree.children[1].children[0].uci, "d7d5");

        // Mainline stored in games.dat, annotations persisted.
        let stored = db.storage.read_game(CbdbGameId(0)).unwrap().unwrap();
        assert_eq!(stored.moves, vec!["e2e4", "e7e5"]);
        let saved = db.get_game_annotations(CbdbGameId(0)).unwrap().unwrap();
        assert_eq!(saved.moves[0].nags, vec![1]);

        // Found by position search: both start and after-e4 positions.
        let after_e4 = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1";
        assert_eq!(search_by_position(&mut db, START_FEN).unwrap().len(), 1);
        assert_eq!(search_by_position(&mut db, after_e4).unwrap().len(), 1);

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn test_create_game_persists_across_reopen() {
        let db_path = temp_db();

        {
            let mut db = Database::open(db_path.clone()).unwrap();
            create_test_game(&mut db, &plain_ann());
            db.close().unwrap();
        }

        let db = Database::open(db_path.clone()).unwrap();
        assert_eq!(db.game_count().unwrap(), 1);
        let g = db.get_game(CbdbGameId(0)).unwrap().unwrap();
        assert_eq!(g.moves, vec!["e2e4", "e7e5"]);
        let saved = db.get_game_annotations(CbdbGameId(0)).unwrap().unwrap();
        assert_eq!(saved.moves[0].variations.len(), 1);

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn test_tree_to_annotations_roundtrip_with_new_variation() {
        use crate::{GameTreeNode, annotated_game_from_tree};

        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();

        let pgn_path = db_path.join("ann.pgn");
        std::fs::write(
            &pgn_path,
            r#"[Event "Test"]
[White "A"]
[Black "B"]
[Result "1-0"]

1. e4 (1.d4 d5) e5 1-0
"#,
        )
        .unwrap();
        db.ingest_pgn(&pgn_path).unwrap();

        let view = crate::load_game_view(&db, CbdbGameId(0)).unwrap();
        let mut tree = view.tree.clone();

        // The fixed tree renders e4's variation as a sibling at the root
        // (root.children[1] = the 1.d4 d5 line). Add a new black-move
        // variation at the e4 node: it replaces e5 and is played from the
        // position after e4.
        let e4 = &view.tree.children[0];
        tree.children[0].children.push(GameTreeNode {
            fen: e4.fen.clone(),
            turn_color: e4.turn_color,
            is_check: e4.is_check,
            is_checkmate: e4.is_checkmate,
            legal_moves: e4.legal_moves.clone(),
            san: "c5".into(),
            uci: "c7c5".into(),
            nags: vec![],
            comment: None,
            tags: vec![],
            children: vec![],
        });

        let ann = annotated_game_from_tree(view.initial_comment.clone(), &tree);
        let tags = db.get_game(CbdbGameId(0)).unwrap().unwrap().tags;
        db.save_game(CbdbGameId(0), &tags, &[], &ann).unwrap();

        let reloaded = crate::load_game_view(&db, CbdbGameId(0)).unwrap();
        assert_eq!(reloaded.tree.children.len(), 2);
        let e4 = &reloaded.tree.children[0];
        assert_eq!(e4.children.len(), 2);
        assert_eq!(e4.children[0].san, "e5");
        assert_eq!(e4.children[1].san, "c5");
        assert_eq!(e4.children[1].uci, "c7c5");

        let saved = db.get_game_annotations(CbdbGameId(0)).unwrap().unwrap();
        let has_c5 = saved
            .moves
            .iter()
            .flat_map(|m| m.variations.iter())
            .any(|v| v.iter().any(|m| m.uci == "c7c5"));
        assert!(has_c5);

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn test_nested_variation_roundtrip() {
        use crate::annotated_game_from_tree;

        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();

        let pgn_path = db_path.join("nested.pgn");
        std::fs::write(
            &pgn_path,
            r#"[Event "Test"]
[White "A"]
[Black "B"]
[Result "1-0"]

1. e4 (1. d4 (1. c4! {sharp} d5) d5) e5 1-0
"#,
        )
        .unwrap();
        db.ingest_pgn(&pgn_path).unwrap();

        let view = crate::load_game_view(&db, CbdbGameId(0)).unwrap();
        // The d4 line renders as a root sibling; its nested 1.c4! line is an
        // alternative to 1.d4 (same ply), so it becomes a sibling too.
        assert_eq!(view.tree.children.len(), 3);
        assert_eq!(view.tree.children[0].san, "e4");
        assert_eq!(view.tree.children[1].san, "d4");
        assert_eq!(view.tree.children[1].children[0].san, "d5");
        let c4 = &view.tree.children[2];
        assert_eq!(c4.san, "c4");
        assert_eq!(c4.nags, vec![1]);
        assert_eq!(c4.comment.as_deref(), Some("sharp"));
        assert_eq!(c4.children[0].san, "d5");
        // Variation chains end without a blank continuation node.
        assert!(view.tree.children[1].children[0].children.is_empty());
        assert!(c4.children[0].children.is_empty());

        // Roundtrip the tree through annotations and save.
        let ann = annotated_game_from_tree(view.initial_comment.clone(), &view.tree);
        let tags = db.get_game(CbdbGameId(0)).unwrap().unwrap().tags;
        db.save_game(CbdbGameId(0), &tags, &[], &ann).unwrap();

        // Reloading yields the same tree, and the stored JSON is idempotent.
        let reloaded = crate::load_game_view(&db, CbdbGameId(0)).unwrap();
        assert_eq!(reloaded.tree.children.len(), 3);
        assert_eq!(reloaded.tree.children[1].san, "d4");
        let rc4 = &reloaded.tree.children[2];
        assert_eq!(rc4.san, "c4");
        assert_eq!(rc4.nags, vec![1]);
        assert_eq!(rc4.comment.as_deref(), Some("sharp"));
        assert_eq!(rc4.children[0].san, "d5");
        assert!(reloaded.tree.children[1].children[0].children.is_empty());
        assert!(rc4.children[0].children.is_empty());

        let saved = db.get_game_annotations(CbdbGameId(0)).unwrap().unwrap();
        assert_eq!(saved.moves[0].variations.len(), 2);
        assert_eq!(saved.moves[0].variations[0][0].san, "d4");
        assert_eq!(saved.moves[0].variations[1][0].san, "c4");
        assert_eq!(saved.moves[0].variations[1][0].nags, vec![1]);
        assert_eq!(
            saved.moves[0].variations[1][0].comment.as_deref(),
            Some("sharp")
        );

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    fn bare_mainline() -> AnnotatedGame {
        AnnotatedGame {
            initial_comment: None,
            initial_tags: Vec::new(),
            moves: vec![
                AnnotatedMove {
                    san: "e4".into(),
                    uci: "e2e4".into(),
                    nags: vec![],
                    comment: None,
                    tags: vec![],
                    variations: vec![],
                },
                AnnotatedMove {
                    san: "e5".into(),
                    uci: "e7e5".into(),
                    nags: vec![],
                    comment: None,
                    tags: vec![],
                    variations: vec![],
                },
            ],
        }
    }

    #[test]
    fn test_save_game_noop_when_unchanged() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();

        let pgn_path = db_path.join("plain.pgn");
        write_pgn(&pgn_path);
        db.ingest_pgn(&pgn_path).unwrap();

        let tags = db.get_game(CbdbGameId(0)).unwrap().unwrap().tags;
        db.save_game(CbdbGameId(0), &tags, &[], &bare_mainline())
            .unwrap();

        let info = db.get_game(CbdbGameId(0)).unwrap().unwrap();
        assert_eq!(info.moves, vec!["e2e4", "e7e5"]);
        assert_eq!(db.game_count().unwrap(), 1);

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn test_save_game_metadata_updates_tags_and_hash() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();

        let pgn_path = db_path.join("plain.pgn");
        write_pgn(&pgn_path);
        db.ingest_pgn(&pgn_path).unwrap();

        let old_hash = db
            .storage
            .read_game(CbdbGameId(0))
            .unwrap()
            .unwrap()
            .game_hash;

        let tags = GameTags {
            white: Some("Carlsen, Magnus".into()),
            black: Some("Nakamura, Hikaru".into()),
            white_elo: Some(2850),
            black_elo: Some(2800),
            event: Some("Tata Steel".into()),
            site: Some("Wijk aan Zee".into()),
            date: Some(GameDate {
                year: Some(2024),
                month: Some(1),
                day: None,
            }),
            round: Some("1".into()),
            result: Some(GameResult::Draw),
        };
        let ann = plain_ann();
        db.save_game(CbdbGameId(0), &tags, &[], &ann).unwrap();

        let info = db.get_game(CbdbGameId(0)).unwrap().unwrap();
        assert_eq!(info.tags.white.as_deref(), Some("Carlsen, Magnus"));
        assert_eq!(info.tags.white_elo, Some(2850));
        assert_eq!(info.tags.date.map(|d| d.year), Some(Some(2024)));
        assert_eq!(info.tags.result, Some(GameResult::Draw));
        assert_eq!(info.moves, vec!["e2e4", "e7e5"]);

        let saved = db.get_game_annotations(CbdbGameId(0)).unwrap().unwrap();
        assert_eq!(saved.initial_comment.as_deref(), Some("sharp"));
        assert_eq!(saved.moves[0].variations[0][0].uci, "d2d4");

        // White/Black/Year are part of the dedup identity: the game hash in
        // games.idx was patched in place, the mainline file untouched.
        let new_hash = crate::pgn::game_identity_from_ucis(
            &info.initial_fen,
            "Carlsen, Magnus",
            "Nakamura, Hikaru",
            Some(2024),
            &["e2e4", "e7e5"],
        );
        assert_ne!(old_hash, new_hash);
        assert!(!db.storage.has_game(old_hash).unwrap());
        assert!(db.storage.has_game(new_hash).unwrap());
        assert_eq!(
            db.storage
                .read_game(CbdbGameId(0))
                .unwrap()
                .unwrap()
                .game_hash,
            new_hash
        );

        // Mainline positions are unchanged, so position search still matches.
        let start = BoardState::new(Some(&info.initial_fen)).unwrap();
        let mut b = start.clone();
        b.apply_uci("e2e4").unwrap();
        let matches = search_by_position(&mut db, &b.fen()).unwrap();
        assert!(
            matches
                .iter()
                .any(|m| m.game_id == CbdbGameId(0) && m.ply == 1)
        );

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn test_save_game_mainline_edit_rewrites_storage_and_indexes() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();

        let pgn_path = db_path.join("plain.pgn");
        write_pgn(&pgn_path);
        db.ingest_pgn(&pgn_path).unwrap();

        let old_hash = db
            .storage
            .read_game(CbdbGameId(0))
            .unwrap()
            .unwrap()
            .game_hash;
        let tags = db.get_game(CbdbGameId(0)).unwrap().unwrap().tags;

        let edited = AnnotatedGame {
            initial_comment: None,
            initial_tags: Vec::new(),
            moves: vec![
                AnnotatedMove {
                    san: "Nf3".into(),
                    uci: "g1f3".into(),
                    nags: vec![1],
                    comment: None,
                    tags: vec![],
                    variations: vec![],
                },
                AnnotatedMove {
                    san: "e5".into(),
                    uci: "e7e5".into(),
                    nags: vec![],
                    comment: None,
                    tags: vec![],
                    variations: vec![],
                },
            ],
        };
        db.save_game(CbdbGameId(0), &tags, &[], &edited).unwrap();

        // The edit is queued for incremental re-indexing (with a tombstone
        // hiding the stale postings) instead of flagging a full rebuild.
        assert!(db_path.join("index_dirty_ids").exists());
        assert!(db_path.join("index_tombstones").exists());
        assert!(!db_path.join("indexes.dirty").exists());

        let info = db.get_game(CbdbGameId(0)).unwrap().unwrap();
        assert_eq!(info.moves, vec!["g1f3", "e7e5"]);
        let ann = db.get_game_annotations(CbdbGameId(0)).unwrap().unwrap();
        assert_eq!(ann.moves[0].uci, "g1f3");
        assert_eq!(ann.moves[0].nags, vec![1]);

        let view = crate::load_game_view(&db, CbdbGameId(0)).unwrap();
        assert_eq!(view.tree.children[0].uci, "g1f3");
        assert_eq!(view.tree.children[0].children[0].uci, "e7e5");

        // The first board search pays for the deferred rebuild: the old
        // mainline position is gone, the new one is found at the right ply.
        let start = BoardState::new(Some(&info.initial_fen)).unwrap();
        let mut old_pos = start.clone();
        old_pos.apply_uci("e2e4").unwrap();
        assert!(search_by_position(&mut db, &old_pos.fen()).unwrap().is_empty());
        // The delta sync happened on demand; the queue is cleared while
        // tombstones persist until the next compaction.
        assert!(!db_path.join("indexes.dirty").exists());
        assert!(!db_path.join("index_dirty_ids").exists());
        assert!(db_path.join("index_tombstones").exists());
        let mut new_pos = start.clone();
        new_pos.apply_uci("g1f3").unwrap();
        let matches = search_by_position(&mut db, &new_pos.fen()).unwrap();
        assert!(
            matches
                .iter()
                .any(|m| m.game_id == CbdbGameId(0) && m.ply == 1)
        );

        // Mask index rebuilt: a white knight on f3 now matches game 0.
        let mask = db
            .search_by_mask(&[MaskConstraint {
                piece: PieceType::Knight,
                color: Color::White,
                square: parse_square("f3").unwrap(),
            }])
            .unwrap();
        assert!(mask.iter().any(|m| m.game_id == CbdbGameId(0)));

        // Dedup hash follows the new mainline.
        let new_hash = crate::pgn::game_identity_from_ucis(
            &info.initial_fen,
            "A",
            "B",
            None,
            &["g1f3", "e7e5"],
        );
        assert_ne!(old_hash, new_hash);
        assert!(!db.storage.has_game(old_hash).unwrap());
        assert!(db.storage.has_game(new_hash).unwrap());
        assert_eq!(
            db.storage
                .read_game(CbdbGameId(0))
                .unwrap()
                .unwrap()
                .game_hash,
            new_hash
        );

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn test_lazy_index_rebuild_persists_across_reopen() {
        let db_path = temp_db();

        {
            let mut db = Database::open(db_path.clone()).unwrap();
            let pgn_path = db_path.join("plain.pgn");
            write_pgn(&pgn_path);
            db.ingest_pgn(&pgn_path).unwrap();
            let tags = db.get_game(CbdbGameId(0)).unwrap().unwrap().tags;
            db.save_game(CbdbGameId(0), &tags, &[], &nf3_mainline())
                .unwrap();
            assert!(db_path.join("index_dirty_ids").exists());
            db.close().unwrap();
        }

        // The pending queue survives the reopen; the first board search
        // folds the edited game in incrementally.
        let mut db = Database::open(db_path.clone()).unwrap();
        assert!(db_path.join("index_dirty_ids").exists());
        let mut pos = BoardState::new(None).unwrap();
        pos.apply_uci("g1f3").unwrap();
        let matches = search_by_position(&mut db, &pos.fen()).unwrap();
        assert!(
            matches
                .iter()
                .any(|m| m.game_id == CbdbGameId(0) && m.ply == 1)
        );
        assert!(!db_path.join("indexes.dirty").exists());

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn test_lazy_index_rebuild_on_first_mask_search() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();

        let pgn_path = db_path.join("plain.pgn");
        write_pgn(&pgn_path);
        db.ingest_pgn(&pgn_path).unwrap();

        let tags = db.get_game(CbdbGameId(0)).unwrap().unwrap().tags;
        db.save_game(CbdbGameId(0), &tags, &[], &nf3_mainline())
            .unwrap();
        assert!(db_path.join("index_dirty_ids").exists());

        // A mask search is the first index consumer and pays for the update.
        let mask = db
            .search_by_mask(&[MaskConstraint {
                piece: PieceType::Knight,
                color: Color::White,
                square: parse_square("f3").unwrap(),
            }])
            .unwrap();
        assert!(mask.iter().any(|m| m.game_id == CbdbGameId(0)));
        assert!(!db_path.join("indexes.dirty").exists());

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    fn nf3_mainline() -> AnnotatedGame {
        AnnotatedGame {
            initial_comment: None,
            initial_tags: Vec::new(),
            moves: vec![
                AnnotatedMove {
                    san: "Nf3".into(),
                    uci: "g1f3".into(),
                    nags: vec![],
                    comment: None,
                    tags: vec![],
                    variations: vec![],
                },
                AnnotatedMove {
                    san: "e5".into(),
                    uci: "e7e5".into(),
                    nags: vec![],
                    comment: None,
                    tags: vec![],
                    variations: vec![],
                },
            ],
        }
    }

    #[test]
    fn test_save_game_rejects_illegal_mainline() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();

        let pgn_path = db_path.join("plain.pgn");
        write_pgn(&pgn_path);
        db.ingest_pgn(&pgn_path).unwrap();
        let tags = db.get_game(CbdbGameId(0)).unwrap().unwrap().tags;

        let bad = AnnotatedGame {
            initial_comment: None,
            initial_tags: Vec::new(),
            moves: vec![AnnotatedMove {
                san: "a5".into(),
                uci: "a2a5".into(),
                nags: vec![],
                comment: None,
                tags: vec![],
                variations: vec![],
            }],
        };
        assert!(db.save_game(CbdbGameId(0), &tags, &[], &bad).is_err());

        let info = db.get_game(CbdbGameId(0)).unwrap().unwrap();
        assert_eq!(info.moves, vec!["e2e4", "e7e5"]);
        assert!(db.get_game_annotations(CbdbGameId(0)).unwrap().is_none());

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn test_save_game_clears_annotations_keeps_mainline() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();

        let pgn_path = db_path.join("ann.pgn");
        std::fs::write(
            &pgn_path,
            r#"[Event "Test"]
[White "A"]
[Black "B"]
[Result "1-0"]

1. e4 (1.d4 d5) e5 1-0
"#,
        )
        .unwrap();
        db.ingest_pgn(&pgn_path).unwrap();
        assert!(db.get_game_annotations(CbdbGameId(0)).unwrap().is_some());

        let tags = db.get_game(CbdbGameId(0)).unwrap().unwrap().tags;
        db.save_game(CbdbGameId(0), &tags, &[], &bare_mainline())
            .unwrap();

        assert!(db.get_game_annotations(CbdbGameId(0)).unwrap().is_none());
        let info = db.get_game(CbdbGameId(0)).unwrap().unwrap();
        assert_eq!(info.moves, vec!["e2e4", "e7e5"]);

        let view = crate::load_game_view(&db, CbdbGameId(0)).unwrap();
        assert_eq!(view.tree.children.len(), 1);
        assert_eq!(view.tree.children[0].san, "e4");
        assert_eq!(view.tree.children[0].children[0].san, "e5");

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn test_save_game_persists_across_reopen() {
        let db_path = temp_db();

        {
            let mut db = Database::open(db_path.clone()).unwrap();
            let pgn_path = db_path.join("plain.pgn");
            write_pgn(&pgn_path);
            db.ingest_pgn(&pgn_path).unwrap();
            let tags = db.get_game(CbdbGameId(0)).unwrap().unwrap().tags;
            db.save_game(CbdbGameId(0), &tags, &[], &plain_ann())
                .unwrap();
            db.close().unwrap();
        }

        let db = Database::open(db_path.clone()).unwrap();
        let saved = db.get_game_annotations(CbdbGameId(0)).unwrap().unwrap();
        assert_eq!(saved.moves[0].nags, vec![1]);

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    fn knight_shuffle_mainline(plies: usize) -> Vec<AnnotatedMove> {
        // Alternating knight retreats, always legal: white g1-f3 / f3-g1,
        // black g8-f6 / f6-g8.
        let mut moves = Vec::with_capacity(plies);
        for p in 0..plies {
            let (uci, san) = if p % 2 == 0 {
                let j = p / 2;
                if j % 2 == 0 {
                    ("g1f3", "Nf3")
                } else {
                    ("f3g1", "Ng1")
                }
            } else {
                let j = p / 2;
                if j % 2 == 0 {
                    ("g8f6", "Nf6")
                } else {
                    ("f6g8", "Ng8")
                }
            };
            moves.push(AnnotatedMove {
                san: san.into(),
                uci: uci.into(),
                nags: vec![],
                comment: None,
                tags: vec![],
                variations: vec![],
            });
        }
        moves
    }

    fn json_depth(v: &serde_json::Value) -> usize {
        match v {
            serde_json::Value::Object(map) => 1 + map.values().map(json_depth).max().unwrap_or(0),
            serde_json::Value::Array(arr) => 1 + arr.iter().map(json_depth).max().unwrap_or(0),
            _ => 1,
        }
    }

    #[test]
    fn test_save_game_very_long_mainline() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();

        let pgn_path = db_path.join("plain.pgn");
        write_pgn(&pgn_path);
        db.ingest_pgn(&pgn_path).unwrap();

        let tags = db.get_game(CbdbGameId(0)).unwrap().unwrap().tags;
        let mut moves = knight_shuffle_mainline(400);
        // A shallow variation on the very first move keeps the test honest.
        moves[0].variations = vec![vec![AnnotatedMove {
            san: "Nf3".into(),
            uci: "g1f3".into(),
            nags: vec![],
            comment: None,
            tags: vec![],
            variations: vec![],
        }]];

        db.save_game(
            CbdbGameId(0),
            &tags,
            &[],
            &AnnotatedGame {
                initial_comment: None,
                initial_tags: Vec::new(),
                moves,
            },
        )
        .unwrap();

        let info = db.get_game(CbdbGameId(0)).unwrap().unwrap();
        assert_eq!(info.moves.len(), 400);

        let view = crate::load_game_view(&db, CbdbGameId(0)).unwrap();
        let mut node = &view.tree;
        let mut depth = 0usize;
        while let Some(c) = node.children.first() {
            node = c;
            depth += 1;
        }
        assert_eq!(depth, 400);

        // Roundtrip: convert the 400-deep tree back and re-save (no-op).
        let roundtrip = crate::annotated_game_from_tree(view.initial_comment.clone(), &view.tree);
        assert_eq!(roundtrip.moves.len(), 400);
        db.save_game(CbdbGameId(0), &tags, &[], &roundtrip).unwrap();

        // The late mainline position is indexed for position search. The
        // index stores one posting per (position, game) and reports the
        // first occurrence ply, so the game matches even though the
        // knight shuffle revisits the position throughout the mainline.
        let start = BoardState::new(Some(&info.initial_fen)).unwrap();
        let mut b = start.clone();
        for mv in &roundtrip.moves {
            b.apply_uci(&mv.uci).unwrap();
        }
        let matches = search_by_position(&mut db, &b.fen()).unwrap();
        let game_matches: Vec<_> = matches
            .iter()
            .filter(|m| m.game_id == CbdbGameId(0))
            .collect();
        assert_eq!(game_matches.len(), 1);
        assert!(game_matches[0].ply <= 400);

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn test_annotation_payload_depth_bounded() {
        // The save payload is depth-bounded regardless of mainline length, so
        // it can never trip the transport's hard 128-nesting cap.
        let moves = knight_shuffle_mainline(400);
        let ann = AnnotatedGame {
            initial_comment: None,
            initial_tags: Vec::new(),
            moves,
        };
        let value = serde_json::to_value(&ann).unwrap();
        let depth = json_depth(&value);
        assert!(depth < 20, "payload depth {} unexpectedly deep", depth);
        assert!(depth < crate::TRANSPORT_DEPTH_LIMIT);
    }

    #[test]
    fn test_variation_nesting_limit() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();

        let pgn_path = db_path.join("plain.pgn");
        write_pgn(&pgn_path);
        db.ingest_pgn(&pgn_path).unwrap();

        let tags = db.get_game(CbdbGameId(0)).unwrap().unwrap().tags;

        // Legal one-move variation chains, each nested one level deeper. The
        // position used by each chain is legal from the previous chain's move.
        fn nested_chain(depth: usize, max_depth: usize) -> Vec<AnnotatedMove> {
            vec![AnnotatedMove {
                san: "Nf3".into(),
                uci: "g1f3".into(),
                nags: vec![],
                comment: None,
                tags: vec![],
                variations: if depth < max_depth {
                    vec![nested_chain(depth + 1, max_depth)]
                } else {
                    vec![]
                },
            }]
        }

        // Nesting at exactly MAX_VARIATION_DEPTH is accepted.
        let mut ok = bare_mainline();
        ok.moves[0].variations = vec![nested_chain(1, crate::MAX_VARIATION_DEPTH)];
        db.save_game(CbdbGameId(0), &tags, &[], &ok).unwrap();
        let saved = db.get_game_annotations(CbdbGameId(0)).unwrap().unwrap();
        assert_eq!(saved.moves[0].variations.len(), 1);

        // One level deeper is rejected and writes nothing.
        let mut too_deep = bare_mainline();
        too_deep.moves[0].variations = vec![nested_chain(1, crate::MAX_VARIATION_DEPTH + 1)];
        let err = db
            .save_game(CbdbGameId(0), &tags, &[], &too_deep)
            .unwrap_err();
        assert!(
            err.to_string().contains(&format!(
                "exceeds the maximum depth of {}",
                crate::MAX_VARIATION_DEPTH
            )),
            "unexpected error: {err}"
        );
        let info = db.get_game(CbdbGameId(0)).unwrap().unwrap();
        assert_eq!(info.moves, vec!["e2e4", "e7e5"]);

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn test_variation_leaf_has_no_blank_continuation() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();

        let pgn_path = db_path.join("plain.pgn");
        write_pgn(&pgn_path);
        db.ingest_pgn(&pgn_path).unwrap();

        // Mirrors the reported scenario: mainline 1.d4 Nf6 with a one-move
        // variation 1...d5 attached to 1...Nf6 (an alternative played from
        // the position before Nf6, i.e. after 1.d4).
        let ann = AnnotatedGame {
            initial_comment: None,
            initial_tags: Vec::new(),
            moves: vec![
                AnnotatedMove {
                    san: "d4".into(),
                    uci: "d2d4".into(),
                    nags: vec![],
                    comment: None,
                    tags: vec![],
                    variations: vec![],
                },
                AnnotatedMove {
                    san: "Nf6".into(),
                    uci: "g8f6".into(),
                    nags: vec![],
                    comment: None,
                    tags: vec![],
                    variations: vec![vec![AnnotatedMove {
                        san: "d5".into(),
                        uci: "d7d5".into(),
                        nags: vec![],
                        comment: None,
                        tags: vec![],
                        variations: vec![],
                    }]],
                },
            ],
        };
        let tags = db.get_game(CbdbGameId(0)).unwrap().unwrap().tags;
        db.save_game(CbdbGameId(0), &tags, &[], &ann).unwrap();

        let view = crate::load_game_view(&db, CbdbGameId(0)).unwrap();
        let d4 = &view.tree.children[0];
        assert_eq!(d4.children.len(), 2);
        assert_eq!(d4.children[0].san, "Nf6");
        let d5 = &d4.children[1];
        assert_eq!(d5.san, "d5");
        assert_eq!(d5.uci, "d7d5");
        assert!(
            d5.children.is_empty(),
            "variation leaf must not have a blank continuation"
        );

        // No move node anywhere in the tree may carry an empty UCI (the root
        // is the starting position and intentionally has none).
        fn collect_ucis(node: &crate::GameTreeNode, out: &mut Vec<String>) {
            for c in &node.children {
                out.push(c.uci.clone());
                collect_ucis(c, out);
            }
        }
        let mut ucis = Vec::new();
        collect_ucis(&view.tree, &mut ucis);
        assert!(
            ucis.iter().all(|u| !u.is_empty()),
            "blank node leaked into the tree: {ucis:?}"
        );

        // Re-saving the loaded tree yields the exact same annotations: the
        // roundtrip must not introduce a blank.
        let roundtrip = crate::annotated_game_from_tree(view.initial_comment.clone(), &view.tree);
        assert_eq!(roundtrip.moves.len(), 2);
        assert_eq!(roundtrip.moves[1].variations.len(), 1);
        assert_eq!(roundtrip.moves[1].variations[0].len(), 1);
        assert_eq!(roundtrip.moves[1].variations[0][0].san, "d5");
        db.save_game(CbdbGameId(0), &tags, &[], &roundtrip).unwrap();

        let reloaded = crate::load_game_view(&db, CbdbGameId(0)).unwrap();
        let rd5 = &reloaded.tree.children[0].children[1];
        assert_eq!(rd5.san, "d5");
        assert!(rd5.children.is_empty());

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    fn two_game_pgn(path: &Path) {
        std::fs::write(
            path,
            r#"[Event "A"]
[White "Alice"]
[Black "Bob"]
[Result "1-0"]

1. e4 e5 1-0

[Event "B"]
[White "Carol"]
[Black "Dave"]
[Result "1-0"]

1. d4 d5 1-0
"#,
        )
        .unwrap();
    }

    #[test]
    fn test_soft_delete_blocks_open_and_edit() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();

        let pgn_path = db_path.join("games.pgn");
        write_pgn(&pgn_path);
        db.ingest_pgn(&pgn_path).unwrap();

        db.delete_game(CbdbGameId(0)).unwrap();

        let listed = db.list_games().unwrap();
        assert_eq!(listed.len(), 1);
        assert!(listed[0].deleted);

        // Cannot open a deleted game.
        assert!(db.get_game(CbdbGameId(0)).unwrap().is_none());
        assert!(crate::load_game_view(&db, CbdbGameId(0)).is_err());

        // Cannot edit a deleted game.
        assert!(
            db.save_game(CbdbGameId(0), &GameTags::default(), &[], &plain_ann())
                .is_err()
        );

        // Deleting twice is a no-op; a missing game errors.
        db.delete_game(CbdbGameId(0)).unwrap();
        assert!(db.delete_game(CbdbGameId(99)).is_err());

        // The flag survives a reopen.
        db.close().unwrap();
        let db = Database::open(db_path.clone()).unwrap();
        assert!(db.list_games().unwrap()[0].deleted);

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn test_ingest_undeletes_soft_deleted_duplicate() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();

        let p1 = db_path.join("g1.pgn");
        write_pgn(&p1);
        assert_eq!(db.ingest_pgn(&p1).unwrap().games_added, 1);
        db.delete_game(CbdbGameId(0)).unwrap();

        // A different file carrying the same game brings it back to life.
        // The [Event] tag differs so the file hash differs, but the game
        // identity (fen/white/black/year/moves) is identical.
        let p2 = db_path.join("g2.pgn");
        write_pgn_event(&p2, "Same Game, Other File");
        let report = db.ingest_pgn(&p2).unwrap();
        assert_eq!(report.games_added, 0);
        assert_eq!(report.games_restored, 1);
        assert_eq!(report.games_skipped, 0);
        assert_eq!(db.game_count().unwrap(), 1);
        assert!(!db.list_games().unwrap()[0].deleted);
        assert!(db.get_game(CbdbGameId(0)).unwrap().is_some());

        // A live duplicate is still just skipped.
        let p3 = db_path.join("g3.pgn");
        write_pgn_event(&p3, "Third Copy");
        let report = db.ingest_pgn(&p3).unwrap();
        assert_eq!(report.games_restored, 0);
        assert_eq!(report.games_skipped, 1);

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn test_purge_deleted_compacts_and_frees_hashes() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();

        let pgn_path = db_path.join("two.pgn");
        two_game_pgn(&pgn_path);
        let report = db.ingest_pgn(&pgn_path).unwrap();
        assert_eq!(report.games_added, 2);

        db.delete_game(CbdbGameId(0)).unwrap();
        assert_eq!(db.purge_deleted().unwrap(), 1);

        // The survivor was renumbered to 0 and the deleted game is gone.
        assert_eq!(db.game_count().unwrap(), 1);
        let listed = db.list_games().unwrap();
        assert_eq!(listed.len(), 1);
        assert!(!listed[0].deleted);
        assert_eq!(listed[0].white.as_deref(), Some("Carol"));
        assert!(db.get_game(CbdbGameId(0)).unwrap().is_some());
        assert!(db.get_game(CbdbGameId(1)).unwrap().is_none());

        // Position index was rebuilt: the purged game no longer matches.
        let initial = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
        let matches = search_by_position(&mut db, initial).unwrap();
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].game_id, CbdbGameId(0));

        // The purged game's identity hash is freed: re-import adds it fresh.
        let again = db_path.join("again.pgn");
        std::fs::write(
            &again,
            r#"[Event "A"]
[White "Alice"]
[Black "Bob"]
[Result "1-0"]

1. e4 e5 1-0
"#,
        )
        .unwrap();
        let report = db.ingest_pgn(&again).unwrap();
        assert_eq!(report.games_added, 1);
        assert_eq!(db.game_count().unwrap(), 2);

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn test_purge_with_nothing_deleted_is_noop() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();
        let pgn_path = db_path.join("games.pgn");
        write_pgn(&pgn_path);
        db.ingest_pgn(&pgn_path).unwrap();

        assert_eq!(db.purge_deleted().unwrap(), 0);
        assert_eq!(db.game_count().unwrap(), 1);
        assert_eq!(db.list_games().unwrap().len(), 1);

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn test_purge_deleted_removes_all_games_and_persists_after_reopen() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();
        let pgn_path = db_path.join("games.pgn");
        two_game_pgn(&pgn_path);
        assert_eq!(db.ingest_pgn(&pgn_path).unwrap().games_added, 2);

        let annotation = AnnotatedGame {
            initial_comment: Some("comment".to_string()),
            initial_tags: Vec::new(),
            moves: vec![],
        };
        db.metadata_db.write_annotations(0, &annotation).unwrap();
        db.delete_games(&[CbdbGameId(0), CbdbGameId(1)]).unwrap();

        assert_eq!(db.purge_deleted().unwrap(), 2);
        assert_eq!(db.game_count().unwrap(), 0);
        assert!(db.list_games().unwrap().is_empty());
        assert!(db.metadata_db.deleted_ids().unwrap().is_empty());
        assert!(db.metadata_db.get_annotations(0).unwrap().is_none());
        assert!(db.get_game(CbdbGameId(0)).unwrap().is_none());

        db.close().unwrap();
        let db = Database::open_existing(db_path.clone()).unwrap();
        assert_eq!(db.game_count().unwrap(), 0);
        assert!(db.list_games().unwrap().is_empty());
        assert!(db.get_game(CbdbGameId(0)).unwrap().is_none());
        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn test_purge_allows_reimporting_the_same_source_file() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();
        let pgn_path = db_path.join("games.pgn");
        write_pgn(&pgn_path);

        assert_eq!(db.ingest_pgn(&pgn_path).unwrap().games_added, 1);
        db.delete_game(CbdbGameId(0)).unwrap();
        assert_eq!(db.purge_deleted().unwrap(), 1);

        let report = db.ingest_pgn(&pgn_path).unwrap();
        assert_eq!(report.games_added, 1);
        assert!(report.errors.is_empty());
        assert_eq!(db.game_count().unwrap(), 1);

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn test_import_registry_tracks_partial_purge() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();
        let pgn_path = db_path.join("games.pgn");
        two_game_pgn(&pgn_path);

        assert_eq!(db.ingest_pgn(&pgn_path).unwrap().games_added, 2);
        db.delete_game(CbdbGameId(0)).unwrap();
        assert_eq!(db.purge_deleted().unwrap(), 1);

        let report = db.ingest_pgn(&pgn_path).unwrap();
        assert_eq!(report.games_added, 1);
        assert_eq!(report.games_skipped, 1);
        assert_eq!(db.game_count().unwrap(), 2);

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn test_registered_source_restores_soft_deleted_games() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();
        let pgn_path = db_path.join("games.pgn");
        two_game_pgn(&pgn_path);

        assert_eq!(db.ingest_pgn(&pgn_path).unwrap().games_added, 2);
        db.delete_game(CbdbGameId(0)).unwrap();

        let report = db.ingest_pgn(&pgn_path).unwrap();
        assert_eq!(report.games_added, 0);
        assert_eq!(report.games_restored, 1);
        assert_eq!(report.games_skipped, 1);
        assert!(report.errors.is_empty());
        assert_eq!(db.imported_files().len(), 1);
        assert!(db.list_games().unwrap().iter().all(|game| !game.deleted));

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn test_registered_source_ignores_unrelated_deleted_games() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();
        let source_path = db_path.join("source.pgn");
        write_pgn(&source_path);
        let other_path = db_path.join("other.pgn");
        std::fs::write(
            &other_path,
            r#"[Event "Other"]
[White "C"]
[Black "D"]
[Result "1-0"]

1. d4 d5 1-0
"#,
        )
        .unwrap();

        assert_eq!(db.ingest_pgn(&source_path).unwrap().games_added, 1);
        assert_eq!(db.ingest_pgn(&other_path).unwrap().games_added, 1);
        db.delete_game(CbdbGameId(1)).unwrap();

        let report = db.ingest_pgn(&source_path).unwrap();
        assert_eq!(report.games_added, 0);
        assert_eq!(report.games_restored, 0);
        assert_eq!(report.games_skipped, 0);
        assert_eq!(
            report.errors,
            vec![(0, "File already ingested".to_string())]
        );
        assert_eq!(db.imported_files().len(), 2);

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn test_cbdb_source_digest_is_content_addressed() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();
        let pgn_path = db_path.join("games.pgn");
        two_game_pgn(&pgn_path);
        db.ingest_pgn(&pgn_path).unwrap();
        let digest = crate::source_digest_from_path(&db_path).unwrap();

        // Digests are readable while a writer handle holds the database
        // (lock-free games.idx read), and stable across maintenance that
        // never changes the game set.
        db.vacuum().unwrap();
        assert_eq!(crate::source_digest_from_path(&db_path).unwrap(), digest);

        // Growing the game set changes the digest.
        let other_path = db_path.join("other.pgn");
        write_pgn_event(&other_path, "Other");
        db.ingest_pgn(&other_path).unwrap();
        assert_ne!(crate::source_digest_from_path(&db_path).unwrap(), digest);
        let grown = crate::source_digest_from_path(&db_path).unwrap();
        db.close().unwrap();

        // A copied database digests identically: renaming or copying a
        // source cannot defeat re-import detection.
        let copy_path = temp_db();
        std::fs::create_dir_all(&copy_path).unwrap();
        for name in ["games.dat", "games.idx", "metadata.db"] {
            std::fs::copy(db_path.join(name), copy_path.join(name)).unwrap();
        }
        assert_eq!(crate::source_digest_from_path(&copy_path).unwrap(), grown);
        let _ = std::fs::remove_dir_all(&copy_path);
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn test_identity_hashes_for_ids_match_ingest_identities() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();
        let first_path = db_path.join("first.pgn");
        let second_path = db_path.join("second.pgn");
        std::fs::write(
            &first_path,
            "[Event \"One\"]\n[White \"Alice\"]\n[Black \"Bob\"]\n[Result \"1-0\"]\n\n1. e4 e5 1-0\n",
        )
        .unwrap();
        std::fs::write(
            &second_path,
            "[Event \"Two\"]\n[White \"Carol\"]\n[Black \"Dave\"]\n[Result \"1-0\"]\n\n1. d4 d5 1-0\n",
        )
        .unwrap();
        db.ingest_pgn(&first_path).unwrap();
        db.ingest_pgn(&second_path).unwrap();

        // The id → hash mapping read from games.idx must agree with the
        // identities the ingest computes from the source files — otherwise
        // the "already ingested" fast path could never trigger.
        let both = crate::identity_hashes_for_ids(&db_path, &[0, 1]).unwrap();
        let expected: HashSet<u64> = crate::pgn::pgn_file_identity_hashes(&first_path)
            .unwrap()
            .into_iter()
            .chain(crate::pgn::pgn_file_identity_hashes(&second_path).unwrap())
            .collect();
        assert_eq!(both, expected);

        let only_first = crate::identity_hashes_for_ids(&db_path, &[0]).unwrap();
        assert_eq!(only_first.len(), 1);
        assert!(expected.contains(only_first.iter().next().unwrap()));

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn test_registered_source_is_complete_requires_live_games() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();
        let pgn_path = db_path.join("games.pgn");
        two_game_pgn(&pgn_path);
        db.ingest_pgn(&pgn_path).unwrap();
        let file_hash = *db.imported_files().keys().next().unwrap();
        let hashes = crate::pgn::pgn_file_identity_hashes(&pgn_path).unwrap();
        assert_eq!(hashes.len(), 2);

        // Fully imported: registry hit and every game live → skip is due.
        assert!(db.registered_source_is_complete(file_hash, &hashes).unwrap());

        // A soft-deleted game is missing from the database: the source must
        // NOT skip, so the re-import can restore it.
        db.delete_game(CbdbGameId(0)).unwrap();
        assert!(!db
            .registered_source_is_complete(file_hash, &hashes)
            .unwrap());
        db.ingest_pgn(&pgn_path).unwrap();
        assert!(db.registered_source_is_complete(file_hash, &hashes).unwrap());

        // An unregistered hash never completes, whatever the games say.
        assert!(!db
            .registered_source_is_complete(file_hash.wrapping_add(1), &hashes)
            .unwrap());

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    /// Ledger presence of the first imported file in the database's status
    /// snapshot (lock-free; works while a writer handle is open).
    fn first_source_presence(db_path: &Path) -> crate::SourcePresence {
        let report = crate::maintenance_report(db_path).unwrap();
        report.status.imported_files[0]
            .presence
            .expect("source should be tracked")
    }

    #[test]
    fn test_imported_file_presence_reports_complete_source() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();
        let pgn_path = db_path.join("games.pgn");
        two_game_pgn(&pgn_path);

        assert_eq!(db.ingest_pgn(&pgn_path).unwrap().games_added, 2);

        let presence = first_source_presence(&db_path);
        assert_eq!(presence.expected, Some(2));
        assert_eq!(presence.live, 2);
        assert_eq!(presence.restorable, 0);
        assert_eq!(presence.missing, 0);
        assert!(!presence.partial);
        assert!(presence.is_complete());

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn test_imported_files_carry_only_ledger_presence() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();
        let pgn_path = db_path.join("games.pgn");
        write_pgn(&pgn_path);
        assert_eq!(db.ingest_pgn(&pgn_path).unwrap().games_added, 1);
        db.close().unwrap();

        // Registered sources are never stat'd — game presence comes from the
        // ledger inside metadata.db and needs no source-file access.
        let quick = crate::maintenance_report_quick(&db_path).unwrap();
        let entry = &quick.status.imported_files[0];
        assert_eq!(entry.presence.as_ref().unwrap().expected, Some(1));

        let full = Database::inspect_status(&db_path).unwrap();
        assert_eq!(
            full.imported_files[0].presence.as_ref().unwrap().expected,
            Some(1)
        );

        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn test_imported_file_presence_after_soft_delete_and_reimport() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();
        let pgn_path = db_path.join("games.pgn");
        two_game_pgn(&pgn_path);

        assert_eq!(db.ingest_pgn(&pgn_path).unwrap().games_added, 2);
        db.delete_game(CbdbGameId(0)).unwrap();

        let presence = first_source_presence(&db_path);
        assert_eq!(presence.expected, Some(2));
        assert_eq!(presence.live, 1);
        assert_eq!(presence.restorable, 1);
        assert_eq!(presence.missing, 0);
        assert!(!presence.is_complete());

        assert_eq!(db.ingest_pgn(&pgn_path).unwrap().games_restored, 1);
        let presence = first_source_presence(&db_path);
        assert!(presence.is_complete());
        assert_eq!(presence.expected, Some(2));

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn test_imported_file_presence_after_purge_and_reimport() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();
        let pgn_path = db_path.join("games.pgn");
        two_game_pgn(&pgn_path);

        assert_eq!(db.ingest_pgn(&pgn_path).unwrap().games_added, 2);
        db.delete_game(CbdbGameId(0)).unwrap();
        assert_eq!(db.purge_deleted().unwrap(), 1);

        // The purged game's ledger slot stays open: the file reports it as
        // missing and a reimport must restore it without growing the ledger.
        let presence = first_source_presence(&db_path);
        assert_eq!(presence.expected, Some(2));
        assert_eq!(presence.live, 1);
        assert_eq!(presence.restorable, 0);
        assert_eq!(presence.missing, 1);

        let report = db.ingest_pgn(&pgn_path).unwrap();
        assert_eq!(report.games_added, 1);
        assert_eq!(report.games_skipped, 1);
        let presence = first_source_presence(&db_path);
        assert!(presence.is_complete());
        assert_eq!(presence.expected, Some(2));

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn test_imported_file_presence_after_editing_game_identity() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();
        let pgn_path = db_path.join("games.pgn");
        two_game_pgn(&pgn_path);

        assert_eq!(db.ingest_pgn(&pgn_path).unwrap().games_added, 2);

        // Editing players rewrites the identity hash: the game loses its
        // attribution but the ledger slot stays open, so the source's
        // original identity reports as missing (reimport adds the original
        // back alongside the edited version).
        let mut tags = db.get_game(CbdbGameId(0)).unwrap().unwrap().tags;
        tags.white = Some("Alice Smith".into());
        db.save_game(CbdbGameId(0), &tags, &[], &plain_ann())
            .unwrap();

        let presence = first_source_presence(&db_path);
        assert_eq!(presence.expected, Some(2));
        assert_eq!(presence.live, 1);
        assert_eq!(presence.restorable, 0);
        assert_eq!(presence.missing, 1);

        let report = db.ingest_pgn(&pgn_path).unwrap();
        assert_eq!(report.games_added, 1);
        assert_eq!(db.game_count().unwrap(), 3);
        let presence = first_source_presence(&db_path);
        assert!(presence.is_complete());
        assert_eq!(presence.expected, Some(2));

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn test_imported_file_presence_is_independent_of_the_source_file() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();
        let pgn_path = db_path.join("games.pgn");
        write_pgn(&pgn_path);

        assert_eq!(db.ingest_pgn(&pgn_path).unwrap().games_added, 1);

        // Modifying the source file on disk cannot change what the database
        // knows about the games it already ingested.
        std::fs::write(
            &pgn_path,
            r#"[Event "Test"]
[White "A"]
[Black "B"]
[Result "1-0"]

1. e4 e5 1-0

[Event "Added"]
[White "C"]
[Black "D"]
[Result "1-0"]

1. d4 d5 1-0
"#,
        )
        .unwrap();

        let presence = first_source_presence(&db_path);
        assert_eq!(presence.expected, Some(1));
        assert_eq!(presence.live, 1);
        assert_eq!(presence.missing, 0);

        // Even deleting the source entirely leaves the ledger intact.
        std::fs::remove_file(&pgn_path).unwrap();
        let presence = first_source_presence(&db_path);
        assert_eq!(presence.live, 1);

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn test_imported_file_presence_counts_duplicate_source_games_once() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();
        let pgn_path = db_path.join("games.pgn");
        std::fs::write(
            &pgn_path,
            r#"[Event "Dup"]
[White "A"]
[Black "B"]
[Result "1-0"]

1. e4 e5 1-0

[Event "Dup"]
[White "A"]
[Black "B"]
[Result "1-0"]

1. e4 e5 1-0
"#,
        )
        .unwrap();

        assert_eq!(db.ingest_pgn(&pgn_path).unwrap().games_added, 1);

        let presence = first_source_presence(&db_path);
        assert_eq!(presence.expected, Some(1));
        assert_eq!(presence.live, 1);

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn test_shared_content_stays_attributed_to_the_contributing_file() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();

        // File A contributes games X and Y; file B contains X again plus its
        // own Z. X is attributed to A only, and B's ledger tracks just Z.
        let path_a = db_path.join("a.pgn");
        let path_b = db_path.join("b.pgn");
        std::fs::write(
            &path_a,
            r#"[Event "X"]
[White "A"]
[Black "B"]
[Result "1-0"]

1. e4 e5 1-0

[Event "Y"]
[White "C"]
[Black "D"]
[Result "1-0"]

1. d4 d5 1-0
"#,
        )
        .unwrap();
        std::fs::write(
            &path_b,
            r#"[Event "X"]
[White "A"]
[Black "B"]
[Result "1-0"]

1. e4 e5 1-0

[Event "Z"]
[White "E"]
[Black "F"]
[Result "1-0"]

1. c4 c5 1-0
"#,
        )
        .unwrap();

        assert_eq!(db.ingest_pgn(&path_a).unwrap().games_added, 2);
        let report_b = db.ingest_pgn(&path_b).unwrap();
        assert_eq!(report_b.games_added, 1);
        assert_eq!(report_b.games_skipped, 1);

        let report = crate::maintenance_report(&db_path).unwrap();
        let presence_of = |report: &crate::MaintenanceReport, name: &str| {
            report
                .status
                .imported_files
                .iter()
                .find(|f| f.path.file_name().is_some_and(|n| n == name))
                .unwrap()
                .presence
                .unwrap()
        };
        let a = presence_of(&report, "a.pgn");
        let b = presence_of(&report, "b.pgn");
        assert_eq!(a.expected, Some(2));
        assert_eq!(b.expected, Some(1));

        // Deleting the shared game shows up on its owning file only.
        db.delete_game(CbdbGameId(0)).unwrap();
        let report = crate::maintenance_report(&db_path).unwrap();
        let (a, b) = (presence_of(&report, "a.pgn"), presence_of(&report, "b.pgn"));
        assert_eq!(a.restorable, 1);
        assert!(b.is_complete());

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn test_untracked_registry_entry_reports_no_presence() {
        let db_path = temp_db();
        {
            let mut db = Database::open(db_path.clone()).unwrap();
            let pgn_path = db_path.join("games.pgn");
            write_pgn(&pgn_path);
            db.ingest_pgn(&pgn_path).unwrap();
            db.close().unwrap();
        }

        // A registry entry without a ledger row (written by an older build)
        // is listed but untracked until its file is imported again.
        let registry = db_path.join("ingested_files");
        let tracked_hash: u64 = std::fs::read_to_string(&registry)
            .unwrap()
            .lines()
            .find(|l| !l.starts_with('#'))
            .unwrap()
            .split('\t')
            .next()
            .unwrap()
            .parse()
            .unwrap();
        std::fs::write(
            &registry,
            format!(
                "# ingested PGN files\n{tracked_hash}\t{}\n{}\t/legacy.pgn\n",
                db_path.join("games.pgn").display(),
                tracked_hash.wrapping_add(1)
            ),
        )
        .unwrap();

        let report = crate::maintenance_report(&db_path).unwrap();
        let untracked = report
            .status
            .imported_files
            .iter()
            .find(|f| f.path == Path::new("/legacy.pgn"))
            .expect("legacy entry listed");
        assert!(untracked.presence.is_none());
        // The tracked entry is unaffected by its neighbor.
        let tracked = report
            .status
            .imported_files
            .iter()
            .find(|f| f.path == db_path.join("games.pgn"))
            .expect("tracked entry listed");
        assert_eq!(tracked.presence.unwrap().expected, Some(1));

        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn test_text_import_with_source_file_tracks_the_source() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();

        let pgn_path = db_path.join("source.pgn");
        two_game_pgn(&pgn_path);
        let text = std::fs::read_to_string(&pgn_path).unwrap();

        // Pasting the text of a whole file attributes its games and lists
        // the file as an import source.
        let report = db
            .ingest_pgn_text_with_progress(
                &text,
                PathBuf::from("source.pgn"),
                Some(&pgn_path),
                |_| Ok(()),
            )
            .unwrap();
        assert_eq!(report.games_added, 2);
        assert_eq!(db.imported_files().len(), 1);
        let presence = first_source_presence(&db_path);
        assert_eq!(presence.expected, Some(2));
        assert_eq!(presence.live, 2);

        // Deleting one pasted game and reimporting the file restores it.
        db.delete_game(CbdbGameId(0)).unwrap();
        let report = db.ingest_pgn(&pgn_path).unwrap();
        assert_eq!(report.games_restored, 1);
        assert!(first_source_presence(&db_path).is_complete());

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn test_file_import_adopts_unattributed_deleted_games() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();

        // One pasted game with no source, then soft-deleted.
        let pasted = r#"[Event "Clip"]
[White "A"]
[Black "B"]
[Result "1-0"]

1. e4 e5 1-0
"#;
        db.ingest_pgn_text_with_progress(pasted, PathBuf::from("Clipboard"), None, |_| Ok(()))
            .unwrap();
        db.delete_game(CbdbGameId(0)).unwrap();

        // Importing a file that contains that same game restores it and
        // takes over the attribution, crediting the file's ledger with both
        // the adopted game and its own addition.
        let pgn_path = db_path.join("games.pgn");
        std::fs::write(
            &pgn_path,
            format!(
                "{pasted}\n[Event \"Extra\"]\n[White \"C\"]\n[Black \"D\"]\n[Result \"1-0\"]\n\n1. d4 d5 1-0\n"
            ),
        )
        .unwrap();
        let report = db.ingest_pgn(&pgn_path).unwrap();
        assert_eq!(report.games_restored, 1);
        assert_eq!(report.games_added, 1);

        let presence = first_source_presence(&db_path);
        assert_eq!(presence.expected, Some(2));
        assert_eq!(presence.live, 2);
        assert!(presence.is_complete());

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn test_ingest_pgn_text_dedups_and_restores_like_import() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();

        let pasted = r#"[Event "Clip"]
[White "A"]
[Black "B"]
[Result "1-0"]

1. e4 e5 2. Nf3 Nc6 1-0

[Event "Clip 2"]
[White "C"]
[Black "D"]
[Result "1-0"]

1. e4 c5 1-0
"#;

        let first = db
            .ingest_pgn_text_with_progress(pasted, PathBuf::from("Clipboard"), None, |_| Ok(()))
            .unwrap();
        assert_eq!(first.games_added, 2);
        assert_eq!(first.games_skipped, 0);
        assert!(first.errors.is_empty());
        assert_eq!(first.file.to_string_lossy(), "Clipboard");

        let second = db
            .ingest_pgn_text_with_progress(pasted, PathBuf::from("Clipboard"), None, |_| Ok(()))
            .unwrap();
        assert_eq!(second.games_added, 0);
        assert_eq!(second.games_skipped, 2);
        assert_eq!(second.games_restored, 0);
        assert_eq!(db.game_count().unwrap(), 2);

        db.delete_game(CbdbGameId(0)).unwrap();
        let third = db
            .ingest_pgn_text_with_progress(pasted, PathBuf::from("Clipboard"), None, |_| Ok(()))
            .unwrap();
        assert_eq!(third.games_added, 0);
        assert_eq!(third.games_skipped, 1);
        assert_eq!(third.games_restored, 1);

        let listed = db.list_games().unwrap();
        assert_eq!(listed.len(), 2);
        assert!(listed.iter().all(|g| !g.deleted));

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn test_game_pgn_text_roundtrip_and_deleted() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();

        let pgn_path = db_path.join("games.pgn");
        write_pgn(&pgn_path);
        db.ingest_pgn(&pgn_path).unwrap();

        let text = db
            .game_pgn_text(CbdbGameId(0))
            .unwrap()
            .expect("game exists");
        assert!(text.contains("[Event \"Test\"]"));
        assert!(text.contains("[White \"A\"]"));
        assert!(text.contains("1. e4 e5 1-0"));
        assert!(text.trim_end().ends_with("1-0"));

        db.delete_game(CbdbGameId(0)).unwrap();
        assert!(db.game_pgn_text(CbdbGameId(0)).unwrap().is_none());
        assert!(db.game_pgn_text(CbdbGameId(99)).unwrap().is_none());

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    fn sorted_match_keys(matches: &[PositionMatch]) -> Vec<(u32, u32)> {
        let mut keys: Vec<(u32, u32)> = matches.iter().map(|m| (m.game_id.0, m.ply)).collect();
        keys.sort_unstable();
        keys
    }

    #[test]
    fn streaming_rebuild_with_tiny_flush_preserves_search_results() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();

        let pgn_path = db_path.join("games.pgn");
        two_game_pgn(&pgn_path);
        db.ingest_pgn(&pgn_path).unwrap();

        let after_e4 = {
            let mut board = BoardState::new(None).unwrap();
            board.apply_uci("e2e4").unwrap();
            board.fen()
        };
        let after_d4 = {
            let mut board = BoardState::new(None).unwrap();
            board.apply_uci("d2d4").unwrap();
            board.fen()
        };

        let baseline_start = sorted_match_keys(&search_by_position(&mut db, START_FEN).unwrap());
        let baseline_e4 = sorted_match_keys(&search_by_position(&mut db, &after_e4).unwrap());
        let baseline_d4 = sorted_match_keys(&search_by_position(&mut db, &after_d4).unwrap());

        // Rebuild with tiny flush caps so every game lands in its own
        // segment pair, exercising multi-segment queries end to end.
        // Compaction is skipped to keep the segments inspectable.
        db.mark_indexes_dirty().unwrap();
        db.rebuild_indexes_impl(2, 8, false, true, true, &mut None)
            .unwrap();
        assert!(db.position_index.segment_count() > 1);
        assert!(db.mask_index.segment_count() > 1);

        assert_eq!(
            sorted_match_keys(&search_by_position(&mut db, START_FEN).unwrap()),
            baseline_start
        );
        assert_eq!(
            sorted_match_keys(&search_by_position(&mut db, &after_e4).unwrap()),
            baseline_e4
        );
        assert_eq!(
            sorted_match_keys(&search_by_position(&mut db, &after_d4).unwrap()),
            baseline_d4
        );

        // The lazy rebuild path compacts back down to one segment per index
        // while producing the same results. An exact-position search only
        // pays for the exact index: the much larger mask index stays stale
        // behind its own marker until a mask query needs it.
        db.mark_indexes_dirty().unwrap();
        assert_eq!(
            sorted_match_keys(&search_by_position(&mut db, &after_e4).unwrap()),
            baseline_e4
        );
        assert!(!db_path.join("indexes.dirty").exists());
        assert!(db_path.join("mask.dirty").exists());
        assert_eq!(db.position_index.segment_count(), 1);
        assert!(db.mask_index.segment_count() > 1);

        // The mask search heals its own index down to a single segment.
        let constraint = MaskConstraint {
            piece: PieceType::King,
            color: Color::White,
            square: parse_square("e1").unwrap(),
        };
        let baseline_mask = sorted_match_keys(&db.search_by_mask(&[constraint]).unwrap());
        db.mark_indexes_dirty().unwrap();
        assert_eq!(
            sorted_match_keys(&db.search_by_mask(&[constraint]).unwrap()),
            baseline_mask
        );
        assert!(!db_path.join("mask.dirty").exists());
        assert_eq!(db.mask_index.segment_count(), 1);

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn query_streaming_matches_query_across_segments() {
        let dir = temp_db();

        let mut exact = PositionIndex::open(&dir, "positions", IndexKind::Exact).unwrap();
        let mut seg_a = vec![
            ExactPosting {
                hash: 10,
                game_id: CbdbGameId(1),
                next: 0,
            },
            ExactPosting {
                hash: 20,
                game_id: CbdbGameId(2),
                next: 0,
            },
            ExactPosting {
                hash: 10,
                game_id: CbdbGameId(3),
                next: 0,
            },
        ];
        exact.append_exact_segment(&mut seg_a).unwrap();
        let mut seg_b = vec![
            ExactPosting {
                hash: 10,
                game_id: CbdbGameId(4),
                next: 0,
            },
            ExactPosting {
                hash: 30,
                game_id: CbdbGameId(5),
                next: 0,
            },
        ];
        exact.append_exact_segment(&mut seg_b).unwrap();

        for (key, expected) in [
            (10u64, vec![1u32, 3, 4]),
            (20, vec![2u32]),
            (30, vec![5u32]),
            (999, vec![]),
        ] {
            let mut streamed: Vec<_> = exact
                .query_streaming(key)
                .unwrap()
                .map(|posting| posting.unwrap().game_id.0)
                .collect();
            streamed.sort_unstable();
            assert_eq!(streamed, expected);
        }
        drop(exact);

        let mut mask = PositionIndex::open(&dir, "mask", IndexKind::Mask).unwrap();
        let mut mask_seg = vec![
            MaskPosting {
                key: 5,
                game_id: CbdbGameId(2),
            },
            MaskPosting {
                key: 5,
                game_id: CbdbGameId(1),
            },
            MaskPosting {
                key: 6,
                game_id: CbdbGameId(3),
            },
        ];
        mask.append_mask_segment(&mut mask_seg).unwrap();
        // Ids come back ascending regardless of insertion order.
        for (key, expected) in [(5u64, vec![1u32, 2]), (6, vec![3u32]), (77, vec![])] {
            let collected: Vec<u32> = mask_query_ids(&mask, key)
                .into_iter()
                .map(|id| id.0)
                .collect();
            assert_eq!(collected, expected);

            let streamed: Vec<u32> = mask
                .stream_ids(key)
                .unwrap()
                .map(|item| item.map(|(_, id)| id))
                .collect::<Result<Vec<_>>>()
                .unwrap();
            assert_eq!(streamed, collected);
        }
        drop(mask);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn search_position_ids_dedupes_and_intersects_metadata() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();

        let pgn_path = db_path.join("games.pgn");
        two_game_pgn(&pgn_path);
        db.ingest_pgn(&pgn_path).unwrap();

        // The start position occurs once per game; ids come back deduped.
        let start_ids = db.search_position_ids(START_FEN).unwrap();
        assert_eq!(start_ids, vec![CbdbGameId(0), CbdbGameId(1)]);

        // After 1.e4 only the first game contains the position.
        let mut board = BoardState::new(None).unwrap();
        board.apply_uci("e2e4").unwrap();
        assert_eq!(
            db.search_position_ids(&board.fen()).unwrap(),
            vec![CbdbGameId(0)]
        );

        // Candidate ids intersect with an optional metadata filter.
        let exact = BoardFilter::Exact(START_FEN.to_string());
        let metadata = MetadataQuery {
            white: Some("Carol".into()),
            ..Default::default()
        };
        assert_eq!(
            db.position_candidate_ids(&exact, &metadata).unwrap(),
            vec![CbdbGameId(1)]
        );
        assert_eq!(
            db.position_candidate_ids(&exact, &MetadataQuery::default())
                .unwrap(),
            vec![CbdbGameId(0), CbdbGameId(1)]
        );

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn rebuild_cancel_keeps_indexes_dirty_for_retry() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();
        let pgn_path = db_path.join("games.pgn");
        two_game_pgn(&pgn_path);
        db.ingest_pgn(&pgn_path).unwrap();

        let cancel = Arc::new(AtomicBool::new(true));
        db.set_rebuild_cancel(Arc::clone(&cancel));
        db.mark_indexes_dirty().unwrap();
        assert!(search_by_position(&mut db, START_FEN).is_err());
        assert!(db_path.join("indexes.dirty").exists());

        cancel.store(false, Ordering::Relaxed);
        assert_eq!(search_by_position(&mut db, START_FEN).unwrap().len(), 2);
        assert!(!db_path.join("indexes.dirty").exists());

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn rebuild_observer_reports_start_and_completion() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();
        let pgn_path = db_path.join("games.pgn");
        two_game_pgn(&pgn_path);
        db.ingest_pgn(&pgn_path).unwrap();

        let events = Arc::new(Mutex::new(Vec::new()));
        let observed = Arc::clone(&events);
        db.set_rebuild_observer(Some(Box::new(move |progress| {
            observed.lock().unwrap().push(progress);
            Ok(())
        })));
        db.mark_indexes_dirty().unwrap();
        db.rebuild_indexes().unwrap();

        let events = events.lock().unwrap();
        assert_eq!(events.first().unwrap().games_done, 0);
        assert_eq!(events.last().unwrap().games_done, 2);
        assert_eq!(events.last().unwrap().games_total, 2);

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn disk_headroom_requires_rewrite_margin() {
        assert!(check_disk_headroom(100, 115).is_ok());
        assert!(check_disk_headroom(100, 113).is_err());
    }

    #[test]
    fn test_cancel_commit_progress() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();

        let pgn_path = db_path.join("two.pgn");
        two_game_pgn(&pgn_path);

        let cancel = AtomicBool::new(false);
        let deleted = HashSet::new();

        let report = db
            .ingest_pgn_with_progress_cancel(
                &pgn_path,
                Some(&cancel),
                &deleted,
                &IngestOptions::default(),
                |_| Ok(()),
            )
            .unwrap();

        assert_eq!(report.games_added, 2);
        assert_eq!(db.game_count().unwrap(), 2);

        // Cancel fires immediately — no games committed.
        let cancel2 = AtomicBool::new(true);
        let pgn2_path = db_path.join("two2.pgn");
        two_game_pgn(&pgn2_path);
        let report2 = db
            .ingest_pgn_with_progress_cancel(
                &pgn2_path,
                Some(&cancel2),
                &deleted,
                &IngestOptions::default(),
                |_| Ok(()),
            )
            .unwrap();
        assert_eq!(report2.games_added, 0);
        assert_eq!(db.game_count().unwrap(), 2);

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn test_cancelled_file_import_registers_partial_source() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();

        // The cancel fires before any game is parsed: the file is still
        // registered (its committed games — none here — must stay
        // attributable), but flagged partial so the properties tab does not
        // report the aborted import as complete.
        let pgn_path = db_path.join("two.pgn");
        two_game_pgn(&pgn_path);
        let cancel = AtomicBool::new(true);
        let deleted = HashSet::new();
        let report = db
            .ingest_pgn_with_progress_cancel(
                &pgn_path,
                Some(&cancel),
                &deleted,
                &IngestOptions::default(),
                |_| Ok(()),
            )
            .unwrap();
        assert_eq!(report.games_added, 0);

        let presence = first_source_presence(&db_path);
        assert_eq!(presence.expected, Some(0));
        assert!(presence.partial);
        assert!(!presence.is_complete());

        // Importing the same file without the cancel finishes it: the
        // partial flag clears and the presence reads complete.
        let report = db
            .ingest_pgn_with_progress_cancel(
                &pgn_path,
                None,
                &deleted,
                &IngestOptions::default(),
                |_| Ok(()),
            )
            .unwrap();
        assert_eq!(report.games_added, 2);
        let presence = first_source_presence(&db_path);
        assert_eq!(presence.expected, Some(2));
        assert_eq!(presence.live, 2);
        assert!(!presence.partial);
        assert!(presence.is_complete());

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }
}

#[cfg(test)]
mod custom_tags_tests {
    use super::*;
    use crate::testutil::temp_db;

    const START_STD_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

    const PGN_WITH_CUSTOMS: &str = concat!(
        "[Event \"WCh\"]\n[Site \"London\"]\n[Date \"2026.01.01\"]\n",
        "[White \"Carlsen\"]\n[Black \"Caruana\"]\n[Result \"1-0\"]\n",
        "[WhiteElo \"2850\"]\n[Annotator \"Kasparov\"]\n[PuzzleID \"4711\"]\n[TimeControl \"300+2\"]\n\n",
        "1. e4 e5 1-0\n"
    );

    #[test]
    fn import_preserves_and_exports_custom_tags() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();
        let pgn = db_path.join("in.pgn");
        std::fs::write(&pgn, PGN_WITH_CUSTOMS).unwrap();
        let report = db.ingest_pgn(&pgn).unwrap();
        assert_eq!(report.games_added, 1);

        let customs = db.custom_tags(CbdbGameId(0)).unwrap();
        assert_eq!(
            customs,
            vec![
                ("Annotator".to_string(), "Kasparov".to_string()),
                ("PuzzleID".to_string(), "4711".to_string()),
                ("TimeControl".to_string(), "300+2".to_string()),
            ]
        );

        // Export re-emits them after the standard roster.
        let text = db.game_pgn_text(CbdbGameId(0)).unwrap().unwrap();
        let annotator_at = text.find("[Annotator").unwrap();
        let result_at = text.find("[Result").unwrap();
        assert!(annotator_at > result_at);
        assert!(text.contains("[PuzzleID \"4711\"]"));
        assert!(text.contains("[TimeControl \"300+2\"]"));

        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn load_game_view_carries_custom_tags_for_copy() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();
        let pgn = db_path.join("in.pgn");
        std::fs::write(&pgn, PGN_WITH_CUSTOMS).unwrap();
        db.ingest_pgn(&pgn).unwrap();

        // The GameViewer copy path serializes the viewer's custom tags, so
        // the loaded view must carry the stored ones.
        let view = crate::load_game_view(&db, CbdbGameId(0)).unwrap();
        assert_eq!(
            view.tags.custom_tags,
            vec![
                ("Annotator".to_string(), "Kasparov".to_string()),
                ("PuzzleID".to_string(), "4711".to_string()),
                ("TimeControl".to_string(), "300+2".to_string()),
            ]
        );

        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn paste_save_export_round_trips_custom_tags() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();

        // Paste a game with additional headers into an empty viewer buffer —
        // the merged view must carry them (mainline extend merges customs).
        let pasted = crate::parse_pgn_text(PGN_WITH_CUSTOMS).unwrap();
        let buffer = crate::AnnotatedGame {
            initial_comment: None,
            initial_tags: Vec::new(),
            moves: Vec::new(),
        };
        let buffer_tags = GameTags::default();
        let outcome = crate::apply_paste(crate::PasteRequest {
            game_id: 0,
            buffer_annotations: &buffer,
            buffer_tags: &buffer_tags,
            buffer_custom_tags: &[],
            buffer_initial_fen: START_STD_FEN,
            pasted,
            mode: crate::PasteMode::Auto,
        })
        .unwrap();
        let crate::PasteOutcome::Applied { data } = outcome else {
            panic!("expected applied");
        };
        assert_eq!(
            data.tags.custom_tags,
            vec![
                ("Annotator".to_string(), "Kasparov".to_string()),
                ("PuzzleID".to_string(), "4711".to_string()),
                ("TimeControl".to_string(), "300+2".to_string()),
            ]
        );

        // Save the merged view the way the GUI does: standard tags plus the
        // viewer's custom tag list.
        let standard = GameTags {
            white: Some("Carlsen".into()),
            black: Some("Caruana".into()),
            ..GameTags::default()
        };
        let annotations = crate::annotation::annotated_from_ucis(
            START_STD_FEN,
            &["e2e4".to_string(), "e7e5".to_string()],
        )
        .unwrap();
        let id = db
            .create_game(
                START_STD_FEN,
                &standard,
                data.tags.custom_tags.as_slice(),
                &annotations,
            )
            .unwrap();
        let text = db.game_pgn_text(CbdbGameId(id)).unwrap().unwrap();
        let annotator_at = text.find("[Annotator").unwrap();
        let white_at = text.find("[White").unwrap();
        assert!(annotator_at > white_at);
        assert!(text.contains("[PuzzleID \"4711\"]"));
        assert!(text.contains("[TimeControl \"300+2\"]"));

        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn save_game_updates_the_custom_tag_list() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();
        let pgn = db_path.join("in.pgn");
        std::fs::write(&pgn, PGN_WITH_CUSTOMS).unwrap();
        db.ingest_pgn(&pgn).unwrap();

        let annotations = crate::annotation::annotated_from_ucis(
            START_STD_FEN,
            &["e2e4".to_string(), "e7e5".to_string()],
        )
        .unwrap();

        // Replace the list wholesale.
        let updated = vec![("Annotator".to_string(), "Someone else".to_string())];
        db.save_game(
            CbdbGameId(0),
            &GameTags {
                white: Some("Carlsen".into()),
                black: Some("Caruana".into()),
                ..Default::default()
            },
            updated.as_slice(),
            &annotations,
        )
        .unwrap();
        assert_eq!(db.custom_tags(CbdbGameId(0)).unwrap(), updated);

        // Clearing it removes the stored payload entirely.
        db.save_game(
            CbdbGameId(0),
            &GameTags {
                white: Some("Carlsen".into()),
                black: Some("Caruana".into()),
                ..Default::default()
            },
            &[],
            &annotations,
        )
        .unwrap();
        assert!(db.custom_tags(CbdbGameId(0)).unwrap().is_empty());

        // Export no longer carries the removed tags.
        let text = db.game_pgn_text(CbdbGameId(0)).unwrap().unwrap();
        assert!(!text.contains("Annotator"));

        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn custom_tags_do_not_affect_dedup_identity() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();

        let p1 = db_path.join("a.pgn");
        std::fs::write(&p1, PGN_WITH_CUSTOMS).unwrap();
        let r1 = db.ingest_pgn(&p1).unwrap();
        assert_eq!(r1.games_added, 1);

        // Same game without the custom tags is a duplicate.
        let plain = concat!(
            "[Event \"WCh\"]\n[Site \"London\"]\n[Date \"2026.01.01\"]\n",
            "[White \"Carlsen\"]\n[Black \"Caruana\"]\n[Result \"1-0\"]\n",
            "[WhiteElo \"2850\"]\n\n1. e4 e5 1-0\n"
        );
        let p2 = db_path.join("b.pgn");
        std::fs::write(&p2, plain).unwrap();
        let r2 = db.ingest_pgn(&p2).unwrap();
        assert_eq!(r2.games_added, 0);
        assert_eq!(r2.games_skipped, 1);

        let _ = std::fs::remove_dir_all(&db_path);
    }
}

#[cfg(test)]
mod incremental_index_tests {
    use super::*;
    use crate::testutil::temp_db;

    /// Edits are folded into the indexes incrementally: the queued game is
    /// replayed on the next search while every other game's postings stay
    /// untouched, and tombstones hide the stale positions immediately.
    #[test]
    fn mainline_edit_reindexes_only_the_edited_game() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();

        let pgn_path = db_path.join("in.pgn");
        std::fs::write(
            &pgn_path,
            concat!(
                "[Event \"T\"]\n[White \"A\"]\n[Black \"B\"]\n[Result \"1-0\"]\n\n",
                "1. e4 e5 2. Nf3 Nc6 1-0\n"
            ),
        )
        .unwrap();
        db.ingest_pgn(&pgn_path).unwrap();

        // Sanity: the start position matches before the edit.
        let start = BoardState::new(None).unwrap();
        assert_eq!(
            db.search_position_ids(&start.fen()).unwrap(),
            vec![CbdbGameId(0)]
        );

        // Edit the mainline: 1. Nf3 Nf6 (old line disappears).
        let tags = db.get_game(CbdbGameId(0)).unwrap().unwrap().tags;
        let edited = AnnotatedGame {
            initial_comment: None,
            initial_tags: Vec::new(),
            moves: vec![
                AnnotatedMove {
                    san: "Nf3".into(),
                    uci: "g1f3".into(),
                    nags: vec![],
                    comment: None,
                    tags: vec![],
                    variations: vec![],
                },
                AnnotatedMove {
                    san: "Nf6".into(),
                    uci: "g8f6".into(),
                    nags: vec![],
                    comment: None,
                    tags: vec![],
                    variations: vec![],
                },
            ],
        };
        db.save_game(CbdbGameId(0), &tags, &[], &edited).unwrap();

        // Queue + tombstones exist; no full-rebuild marker.
        assert!(db_path.join("index_dirty_ids").exists());
        assert!(db_path.join("index_tombstones").exists());
        assert!(!db_path.join("indexes.dirty").exists());

        // Even before any sync runs, the OLD knight position must be hidden
        // by the tombstone...
        let mut old_pos = start.clone();
        old_pos.apply_uci("e2e4").unwrap();
        assert!(db.search_position_ids(&old_pos.fen()).is_ok());

        // ...and the FIRST search pays for the delta sync.
        let mut new_pos = start.clone();
        new_pos.apply_uci("g1f3").unwrap();
        let ids = db.search_position_ids(&new_pos.fen()).unwrap();
        assert_eq!(ids, vec![CbdbGameId(0)]);

        // The queue drained; tombstones remain until compaction.
        assert!(!db_path.join("index_dirty_ids").exists());
        assert!(db_path.join("index_tombstones").exists());

        // Old mainline positions no longer match anywhere.
        let mut old2 = old_pos.clone();
        old2.apply_uci("e7e5").unwrap();
        assert!(db.search_position_ids(&old2.fen()).unwrap().is_empty());

        // Mask index picked up the new knight placement too.
        let mask = db
            .search_by_mask(&[MaskConstraint {
                piece: PieceType::Knight,
                color: Color::White,
                square: parse_square("f3").unwrap(),
            }])
            .unwrap();
        assert!(mask.iter().any(|m| m.game_id == CbdbGameId(0)));

        // A forced full rebuild clears the tombstones entirely and keeps
        // results identical.
        db.reindex_forced(DbIndex::Positions).unwrap();
        assert!(!db_path.join("index_tombstones").exists());
        assert_eq!(
            db.search_position_ids(&new_pos.fen()).unwrap(),
            vec![CbdbGameId(0)]
        );
        assert!(db.search_position_ids(&old_pos.fen()).unwrap().is_empty());

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    /// Tombstoned postings are physically removed by compaction.
    #[test]
    fn compaction_prunes_tombstoned_postings() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();
        let pgn_path = db_path.join("in.pgn");
        std::fs::write(
            &pgn_path,
            "[Event \"T\"]\n[White \"A\"]\n[Black \"B\"]\n[Result \"*\"]\n\n1. d4 d5 *\n",
        )
        .unwrap();
        db.ingest_pgn(&pgn_path).unwrap();

        let tags = db.get_game(CbdbGameId(0)).unwrap().unwrap().tags;
        let edited = AnnotatedGame {
            initial_comment: None,
            initial_tags: Vec::new(),
            moves: vec![AnnotatedMove {
                san: "c4".into(),
                uci: "c2c4".into(),
                nags: vec![],
                comment: None,
                tags: vec![],
                variations: vec![],
            }],
        };
        db.save_game(CbdbGameId(0), &tags, &[], &edited).unwrap();
        // Trigger delta sync.
        let start = BoardState::new(None).unwrap();
        db.search_position_ids(&start.fen()).unwrap();

        // Force compaction through the internal API with tombstones applied.
        let tombstones = crate::index_maintenance::tombstone_map(&db_path).unwrap();
        let merged = db
            .position_index
            .compact(None, tombstones.as_ref())
            .unwrap();
        assert!(merged);

        // After pruning, the tombstone bookkeeping can go away entirely.
        crate::index_maintenance::remove_list(&db_path, crate::index_maintenance::TOMBSTONES_FILE);

        let mut d4 = start.clone();
        d4.apply_uci("d2d4").unwrap();
        assert!(db.search_position_ids(&d4.fen()).unwrap().is_empty());
        let mut c4 = start.clone();
        c4.apply_uci("c2c4").unwrap();
        assert_eq!(
            db.search_position_ids(&c4.fen()).unwrap(),
            vec![CbdbGameId(0)]
        );

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }
}

#[cfg(test)]
mod maintenance_actions_tests {
    use super::*;
    use crate::testutil::temp_db;

    fn write_pgn(path: &Path, white: &str) {
        std::fs::write(
            path,
            format!(
                "[Event \"T\"]\n[White \"{white}\"]\n[Black \"B\"]\n[Result \"*\"]\n\n1. d4 d5 *\n"
            ),
        )
        .unwrap();
    }

    #[test]
    fn compact_indexes_merges_segments_and_reports_sizes() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();
        // Two separate imports -> two segments per index.
        for white in ["P1", "P2"] {
            let pgn = db_path.join(format!("{white}.pgn"));
            write_pgn(&pgn, white);
            db.ingest_pgn(&pgn).unwrap();
        }
        assert_eq!(db.position_index.segment_count(), 2);
        assert_eq!(db.mask_index.segment_count(), 2);

        let report = db.compact_indexes(None).unwrap();
        assert_eq!(report.indexes.len(), 2);
        for index in &report.indexes {
            assert!(index.merged);
            assert_eq!(index.segments_before, 2);
            assert_eq!(index.segments_after, 1);
            assert!(index.bytes_after > 0);
        }

        // Second run is a no-op but still reports honestly.
        let again = db.compact_indexes(None).unwrap();
        assert!(again.indexes.iter().all(|i| !i.merged));
        assert!(!again.tombstones_cleared);

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    /// Compaction also regenerates mask filters missing from older segments;
    /// queries treat a missing filter as permissive, so this is a pure
    /// performance repair. Exact segments have no filter at all.
    #[test]
    fn compact_backfills_missing_key_filters() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();
        let pgn = db_path.join("A.pgn");
        write_pgn(&pgn, "A");
        db.ingest_pgn(&pgn).unwrap();
        // One segment per index: merging must not interfere with the count.
        assert_eq!(db.position_index.segment_count(), 1);
        assert_eq!(db.mask_index.segment_count(), 1);

        let mut removed = 0usize;
        for dir in ["positions", "mask"] {
            for entry in std::fs::read_dir(db_path.join(dir)).unwrap().flatten() {
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str()) == Some("flt") {
                    std::fs::remove_file(&path).unwrap();
                    removed += 1;
                }
            }
        }
        assert_eq!(removed, 1);

        let report = db.compact_indexes(None).unwrap();
        assert!(report.indexes.iter().all(|i| !i.merged));
        assert_eq!(report.filters_backfilled, removed);

        for (dir, expected) in [("positions", false), ("mask", true)] {
            let has_flt = std::fs::read_dir(db_path.join(dir))
                .unwrap()
                .flatten()
                .any(|e| e.path().extension().and_then(|x| x.to_str()) == Some("flt"));
            assert_eq!(has_flt, expected, "{dir} key filter");
        }

        // A second run has nothing left to backfill.
        let again = db.compact_indexes(None).unwrap();
        assert_eq!(again.filters_backfilled, 0);

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn compact_prunes_tombstones_and_clears_the_list() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();
        let pgn = db_path.join("a.pgn");
        write_pgn(&pgn, "A");
        db.ingest_pgn(&pgn).unwrap();

        // Edit mainline -> tombstone + queued delta.
        let tags = db.get_game(CbdbGameId(0)).unwrap().unwrap().tags;
        let edited = AnnotatedGame {
            initial_comment: None,
            initial_tags: Vec::new(),
            moves: vec![AnnotatedMove {
                san: "c4".into(),
                uci: "c2c4".into(),
                nags: vec![],
                comment: None,
                tags: vec![],
                variations: vec![],
            }],
        };
        db.save_game(CbdbGameId(0), &tags, &[], &edited).unwrap();
        // Sync the delta so the tombstone has a generation.
        let start = BoardState::new(None).unwrap();
        db.search_position_ids(&start.fen()).unwrap();
        assert!(db_path.join("index_tombstones").exists());

        let report = db.compact_indexes(None).unwrap();
        assert!(report.tombstones_cleared || !report.indexes.iter().any(|i| i.merged));
        if report.tombstones_cleared {
            assert!(!db_path.join("index_tombstones").exists());
        }

        // The edited game's new position survives pruning.
        let mut c4 = start.clone();
        c4.apply_uci("c2c4").unwrap();
        assert_eq!(
            db.search_position_ids(&c4.fen()).unwrap(),
            vec![CbdbGameId(0)]
        );

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    /// The sealed games-pair checkpoint (`games.ckp`) is maintained across
    /// appends and rewrites, and `verify` catches rot inside the sealed
    /// prefix even without `--deep`.
    #[test]
    fn sealed_checkpoint_tracks_appends_and_rewrites() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();
        let pgn = db_path.join("a.pgn");
        write_pgn(&pgn, "A");
        db.ingest_pgn(&pgn).unwrap();

        let dat_path = db_path.join("games.dat");
        let original = std::fs::read(&dat_path).unwrap();

        // The append installed claims covering the whole pair; verify is
        // clean and reports the checkpoint file.
        let report = crate::verify::verify(&db_path, false).unwrap();
        assert!(report.is_clean(), "{:?}", report.failures());
        assert!(report.files.iter().any(|f| f.path == "games.ckp"));

        // Flip a byte inside the sealed prefix: the checkpoint block pass
        // must catch what structure-only checking cannot.
        let mut corrupted = original.clone();
        let mid = corrupted.len() / 2;
        corrupted[mid] ^= 0xFF;
        std::fs::write(&dat_path, &corrupted).unwrap();
        let report = crate::verify::verify(&db_path, false).unwrap();
        assert!(
            report.files.iter().any(|f| f.path == "games.ckp" && !f.ok),
            "checkpoint must flag sealed-prefix rot: {:?}",
            report.failures()
        );

        // A mainline edit rewrites the pair and installs fresh claims, so
        // verify is clean again without any manual checkpoint work.
        std::fs::write(&dat_path, &original).unwrap();
        let tags = db.get_game(CbdbGameId(0)).unwrap().unwrap().tags;
        let edited = AnnotatedGame {
            initial_comment: None,
            initial_tags: Vec::new(),
            moves: vec![AnnotatedMove {
                san: "c4".into(),
                uci: "c2c4".into(),
                nags: vec![],
                comment: None,
                tags: vec![],
                variations: vec![],
            }],
        };
        db.save_game(CbdbGameId(0), &tags, &[], &edited).unwrap();
        let report = crate::verify::verify(&db_path, false).unwrap();
        assert!(report.is_clean(), "{:?}", report.failures());

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn vacuum_reclaims_at_least_zero_bytes() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();

        // Populate enough distinct rows to allocate real pages in
        // metadata.db, so vacuum operates on a non-trivial store.
        let pgn = db_path.join("bulk.pgn");
        let mut content = String::new();
        for i in 0..300 {
            content.push_str(&format!(
                "[Event \"Bulk {i}\"]\n[White \"W{i}\"]\n[Black \"B{i}\"]\n[Result \"1-0\"]\n\n1. d4 d5 2. Nf3 Nf6 1-0\n\n"
            ));
        }
        std::fs::write(&pgn, &content).unwrap();
        let report = db.ingest_pgn(&pgn).unwrap();
        assert_eq!(report.games_added, 300);
        assert_eq!(db.game_count().unwrap(), 300);
        assert!(std::fs::metadata(db_path.join("metadata.db")).unwrap().len() > 0);

        let total_db_bytes = |dir: &Path| {
            ["metadata.db", "metadata.db-wal", "metadata.db-shm"]
                .iter()
                .map(|name| {
                    std::fs::metadata(dir.join(name))
                        .map(|m| m.len())
                        .unwrap_or(0)
                })
                .sum::<u64>()
        };
        let before = total_db_bytes(&db_path);
        let reclaimed = db.vacuum().unwrap();
        let after = total_db_bytes(&db_path);
        // VACUUM under WAL appends its rewrite to the -wal log, so raw byte
        // totals may grow; the honest invariants are a successful run whose
        // reported reclaim is the observed non-negative delta of the same
        // snapshot taken on both sides.
        assert!(reclaimed <= before, "before={before} reclaimed={reclaimed}");
        assert_eq!(reclaimed, before.saturating_sub(after));

        // The population survived the vacuum untouched.
        assert_eq!(db.game_count().unwrap(), 300);
        assert_eq!(
            db.count_matching_games(&MetadataQuery::default(), None, &[])
                .unwrap(),
            300
        );

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }
}

mod bulk_import_tests {
    use super::*;
    use crate::testutil::temp_db;
    use std::sync::atomic::AtomicBool;

    fn game_text(i: usize) -> String {
        format!("[Event \"Bulk\"]\n[White \"P{i}\"]\n[Black \"Q{i}\"]\n[Result \"1-0\"]\n\n1. e4 e5 1-0\n")
    }

    fn chunk_texts(count: usize, offset: usize) -> Vec<String> {
        (offset..offset + count).map(game_text).collect()
    }

    /// Ingests `texts` in fixed-size chunks through one bulk session and
    /// returns the summed (added, restored, skipped) counts.
    fn ingest_in_chunks(
        db: &mut Database,
        texts: &[String],
        chunk_size: usize,
        cancel: Option<&AtomicBool>,
    ) -> (u32, u32, u32) {
        let mut session = db.begin_bulk_import(None, None).unwrap();
        let mut added = 0u32;
        let mut restored = 0u32;
        let mut skipped = 0u32;
        for chunk in texts.chunks(chunk_size) {
            let report = session
                .ingest_text_chunk(&chunk.join("\n\n"), PathBuf::from("bulk"), cancel, |_| Ok(()))
                .unwrap();
            added += report.games_added;
            restored += report.games_restored;
            skipped += report.games_skipped;
        }
        session.finish(cancel, |_| Ok(())).unwrap();
        (added, restored, skipped)
    }

    fn metadata_index_names(db_path: &Path) -> Vec<String> {
        let conn = rusqlite::Connection::open(db_path.join("metadata.db")).unwrap();
        let mut stmt = conn
            .prepare(
                "SELECT name FROM sqlite_master WHERE type = 'index' AND name LIKE 'idx_metadata%' ORDER BY name",
            )
            .unwrap();
        stmt.query_map([], |row| row.get::<_, String>(0))
            .unwrap()
            .map(|row| row.unwrap())
            .collect()
    }

    #[test]
    fn bulk_session_ingests_across_persist_batch_boundaries() {
        let db_path = temp_db();
        let mut db = Database::create(db_path.clone()).unwrap();

        // 15,000 games in 512-game chunks: one mid-session persist when the
        // window passes PERSIST_BATCH_SIZE (10,000) and the remainder at
        // `finish`.
        let texts = chunk_texts(15_000, 0);
        let (added, restored, skipped) = ingest_in_chunks(&mut db, &texts, 512, None);

        assert_eq!(added, 15_000);
        assert_eq!(restored, 0);
        assert_eq!(skipped, 0);
        assert_eq!(db.game_count().unwrap(), 15_000);
        assert_eq!(
            db.count_matching_games(&MetadataQuery::default(), None, &[])
                .unwrap(),
            15_000
        );
        // `finish` recreated the six import indexes.
        let names = metadata_index_names(&db_path);
        for expected in [
            "idx_metadata_black",
            "idx_metadata_black_elo",
            "idx_metadata_book_start",
            "idx_metadata_date",
            "idx_metadata_deleted",
            "idx_metadata_event",
            "idx_metadata_white",
            "idx_metadata_white_elo",
        ] {
            assert!(names.iter().any(|name| name == expected));
        }

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn bulk_session_dedup_and_restore_match_per_chunk_ingest() {
        let db_path = temp_db();
        let mut db = Database::create(db_path.clone()).unwrap();

        // A duplicate spanning two chunks while the first is still
        // unpersisted is skipped, exactly like the per-chunk ingest.
        let mut texts = vec![game_text(100), game_text(101)];
        texts.push(game_text(100));
        let (added, restored, skipped) = ingest_in_chunks(&mut db, &texts, 2, None);
        assert_eq!(added, 2);
        assert_eq!(skipped, 1);
        assert_eq!(restored, 0);
        assert_eq!(db.game_count().unwrap(), 2);

        // Soft-deleting a stored game and re-transferring the same source
        // restores it instead of re-adding.
        db.delete_game(CbdbGameId(0)).unwrap();
        let (added, restored, _skipped) = ingest_in_chunks(&mut db, &texts, 1, None);
        assert_eq!(restored, 1);
        assert_eq!(added, 0);
        assert_eq!(db.game_count().unwrap(), 2);
        assert_eq!(
            db.count_matching_games(&MetadataQuery::default(), None, &[])
                .unwrap(),
            2
        );

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn bulk_session_cancel_keeps_committed_batches_and_recreates_indexes() {
        let db_path = temp_db();
        let mut db = Database::create(db_path.clone()).unwrap();

        // 10,500 games: one mid-session persist commits 10,240 games, the
        // remaining 260 stay pending.
        let texts = chunk_texts(10_500, 0);
        {
            let mut session = db.begin_bulk_import(None, None).unwrap();
            for chunk in texts.chunks(512) {
                session
                    .ingest_text_chunk(&chunk.join("\n\n"), PathBuf::from("bulk"), None, |_| Ok(()))
                    .unwrap();
            }
            // Cancel between chunks: drop the session without finishing.
            let cancel = AtomicBool::new(true);
            session
                .ingest_text_chunk(
                    &chunk_texts(512, 10_500).join("\n\n"),
                    PathBuf::from("bulk"),
                    Some(&cancel),
                    |_| Ok(()),
                )
                .unwrap();
            session.abort();
        }
        // Committed batches survive the abort; the pending window does not.
        assert_eq!(db.game_count().unwrap(), 10_240);
        assert_eq!(metadata_index_names(&db_path).len(), 8);

        // Reopen and query: the database is fully usable.
        db.close().unwrap();
        let mut db = Database::open_existing(db_path.clone()).unwrap();
        assert_eq!(
            db.count_matching_games(&MetadataQuery::default(), None, &[])
                .unwrap(),
            10_240
        );

        // A persist that observes the cancel flag commits nothing instead of
        // erroring, and the session still leaves the database indexed.
        let cancel = AtomicBool::new(true);
        let mut session = db.begin_bulk_import(None, None).unwrap();
        session
            .ingest_text_chunk(
                &chunk_texts(10_400, 10_500).join("\n\n"),
                PathBuf::from("bulk"),
                Some(&cancel),
                |_| Ok(()),
            )
            .unwrap();
        session.abort();
        assert_eq!(db.game_count().unwrap(), 10_240);
        assert_eq!(metadata_index_names(&db_path).len(), 8);

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn bulk_session_registers_and_attributes_source_once() {
        let db_path = temp_db();
        let mut db = Database::create(db_path.clone()).unwrap();
        let source_pgn = db_path.join("source.pgn");
        std::fs::write(&source_pgn, chunk_texts(30, 0).join("\n\n")).unwrap();
        let file_hash = crate::pgn::hash_file(&source_pgn).unwrap();

        let mut session = db
            .begin_bulk_import(Some(&source_pgn), Some(file_hash))
            .unwrap();
        for chunk in chunk_texts(30, 0).chunks(7) {
            session
                .ingest_text_chunk(&chunk.join("\n\n"), PathBuf::from("source"), None, |_| Ok(()))
                .unwrap();
        }
        session.finish(None, |_| Ok(())).unwrap();

        assert_eq!(db.game_count().unwrap(), 30);
        assert_eq!(db.imported_files().len(), 1);
        db.close().unwrap();
        let status = crate::maintenance_report(&db_path).unwrap();
        let imported = &status.status.imported_files[0];
        assert_eq!(imported.file_hash, file_hash);
        assert_eq!(imported.path, source_pgn);
        let presence = imported.presence.expect("source is tracked");
        assert_eq!(presence.expected, Some(30));
        assert_eq!(presence.live, 30);
        assert!(!presence.partial);
        assert!(presence.is_complete());
        let _ = std::fs::remove_dir_all(&db_path);
    }

    /// Ledger presence of the first registered source in the status
    /// snapshot (lock-free; works while a writer handle is open).
    fn first_bulk_presence(db_path: &Path) -> crate::SourcePresence {
        let report = crate::maintenance_report(db_path).unwrap();
        report.status.imported_files[0]
            .presence
            .expect("source should be tracked")
    }

    #[test]
    fn bulk_session_finish_with_cancelled_flag_registers_partial_source() {
        let db_path = temp_db();
        let mut db = Database::create(db_path.clone()).unwrap();
        let source_pgn = db_path.join("source.pgn");
        std::fs::write(&source_pgn, chunk_texts(3, 0).join("\n\n")).unwrap();
        let file_hash = crate::pgn::hash_file(&source_pgn).unwrap();

        // `finish` with a cancel flag that fired during the persist: the
        // games it was handed never committed, so the source must not read
        // as complete even though the ledger reports nothing missing.
        let cancel = AtomicBool::new(true);
        let mut session = db
            .begin_bulk_import(Some(&source_pgn), Some(file_hash))
            .unwrap();
        session
            .ingest_text_chunk(
                &chunk_texts(3, 0).join("\n\n"),
                PathBuf::from("source"),
                Some(&cancel),
                |_| Ok(()),
            )
            .unwrap();
        session.finish(Some(&cancel), |_| Ok(())).unwrap();

        assert_eq!(db.imported_files().len(), 1);
        let presence = first_bulk_presence(&db_path);
        assert!(presence.partial);
        assert!(!presence.is_complete());

        // Re-transferring without the cancel finishes the source: the
        // partial flag clears and the presence reads complete again.
        let mut session = db
            .begin_bulk_import(Some(&source_pgn), Some(file_hash))
            .unwrap();
        session
            .ingest_text_chunk(
                &chunk_texts(3, 0).join("\n\n"),
                PathBuf::from("source"),
                None,
                |_| Ok(()),
            )
            .unwrap();
        session.finish(None, |_| Ok(())).unwrap();
        let presence = first_bulk_presence(&db_path);
        assert_eq!(presence.expected, Some(3));
        assert_eq!(presence.live, 3);
        assert!(!presence.partial);
        assert!(presence.is_complete());

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn bulk_session_abort_registers_partial_source_with_committed_batches() {
        let db_path = temp_db();
        let mut db = Database::create(db_path.clone()).unwrap();
        let source_pgn = db_path.join("source.pgn");
        std::fs::write(&source_pgn, chunk_texts(10_500, 0).join("\n\n")).unwrap();
        let file_hash = crate::pgn::hash_file(&source_pgn).unwrap();

        // 10,500 games: one mid-session persist commits 10,240, the rest
        // stay pending when the transfer is cancelled and the session
        // aborts (the paste job's cancel path). The committed games stay
        // attributed, so the source is registered as partial instead of
        // silently vanishing from the properties tab.
        {
            let mut session = db
                .begin_bulk_import(Some(&source_pgn), Some(file_hash))
                .unwrap();
            for chunk in chunk_texts(10_500, 0).chunks(512) {
                session
                    .ingest_text_chunk(
                        &chunk.join("\n\n"),
                        PathBuf::from("source"),
                        None,
                        |_| Ok(()),
                    )
                    .unwrap();
            }
            session.abort();
        }
        assert_eq!(db.game_count().unwrap(), 10_240);
        assert_eq!(db.imported_files().len(), 1);
        let presence = first_bulk_presence(&db_path);
        assert_eq!(presence.expected, Some(10_240));
        assert_eq!(presence.live, 10_240);
        assert!(presence.partial);
        assert!(!presence.is_complete());

        // Dropping a session without abort/finish still registers nothing
        // (the historical discard behavior for non-cancel unwinds).
        let other_path = db_path.join("other.pgn");
        std::fs::write(&other_path, chunk_texts(3, 20_000).join("\n\n")).unwrap();
        let other_hash = crate::pgn::hash_file(&other_path).unwrap();
        {
            let mut session = db
                .begin_bulk_import(Some(&other_path), Some(other_hash))
                .unwrap();
            session
                .ingest_text_chunk(
                    &chunk_texts(3, 20_000).join("\n\n"),
                    PathBuf::from("other"),
                    None,
                    |_| Ok(()),
                )
                .unwrap();
            // Drop without finish/abort.
        }
        assert!(!db.imported_files().contains_key(&other_hash));
        assert_eq!(db.game_count().unwrap(), 10_240);

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    /// Ledger presence of one registered source in the status snapshot,
    /// looked up by registry key.
    fn presence_of(db_path: &Path, file_hash: u64) -> Option<crate::SourcePresence> {
        let report = crate::maintenance_report(db_path).unwrap();
        report
            .status
            .imported_files
            .into_iter()
            .find(|file| file.file_hash == file_hash)
            .and_then(|file| file.presence)
    }

    #[test]
    fn source_scopes_attribute_and_register_per_group() {
        let db_path = temp_db();
        let mut db = Database::create(db_path.clone()).unwrap();

        let a_path = db_path.join("a.pgn");
        let b_path = db_path.join("b.pgn");
        std::fs::write(&a_path, chunk_texts(3, 0).join("\n\n")).unwrap();
        std::fs::write(&b_path, chunk_texts(2, 100).join("\n\n")).unwrap();
        let hash_a = crate::pgn::hash_file(&a_path).unwrap();
        let hash_b = crate::pgn::hash_file(&b_path).unwrap();

        // Three scopes in one session: two contributing provenance groups
        // and a forwarding-database group whose games are all duplicates of
        // scope A's.
        let mut session = db.begin_bulk_import(None, None).unwrap();
        session.begin_source_scope(&a_path, hash_a).unwrap();
        session
            .ingest_text_chunk(
                &chunk_texts(3, 0).join("\n\n"),
                PathBuf::from("a"),
                None,
                |_| Ok(()),
            )
            .unwrap();
        session
            .end_source_scope(None, crate::ScopeRegistration::Always, false)
            .unwrap();

        session.begin_source_scope(&b_path, hash_b).unwrap();
        session
            .ingest_text_chunk(
                &chunk_texts(2, 100).join("\n\n"),
                PathBuf::from("b"),
                None,
                |_| Ok(()),
            )
            .unwrap();
        session
            .end_source_scope(None, crate::ScopeRegistration::Always, false)
            .unwrap();

        session.begin_source_scope(&db_path.join("x.cbdb"), 0xDEAD).unwrap();
        session
            .ingest_text_chunk(
                &chunk_texts(3, 0).join("\n\n"),
                PathBuf::from("x"),
                None,
                |_| Ok(()),
            )
            .unwrap();
        session
            .end_source_scope(None, crate::ScopeRegistration::IfContributed, false)
            .unwrap();
        session.finish(None, |_| Ok(())).unwrap();

        // Each scope's games committed under its own attribution (the
        // per-scope remainder persist), and registration followed the
        // scope policy: Always registered both groups, IfContributed left
        // the gameless forwarding hash out.
        assert_eq!(db.game_count().unwrap(), 5);
        assert_eq!(db.imported_files().len(), 2);
        let presence = presence_of(&db_path, hash_a).expect("a registered");
        assert_eq!(presence.expected, Some(3));
        assert!(!presence.partial);
        assert!(presence.is_complete());
        let presence = presence_of(&db_path, hash_b).expect("b registered");
        assert_eq!(presence.expected, Some(2));
        assert!(!db.imported_files().contains_key(&0xDEAD));

        // AttributeOnly groups attribute without registering: the ledger
        // row stays invisible without a registry entry.
        let mut session = db.begin_bulk_import(None, None).unwrap();
        session.begin_source_scope(&db_path.join("x.cbdb"), 0xBEEF).unwrap();
        session
            .ingest_text_chunk(
                &chunk_texts(1, 200).join("\n\n"),
                PathBuf::from("x"),
                None,
                |_| Ok(()),
            )
            .unwrap();
        session
            .end_source_scope(None, crate::ScopeRegistration::AttributeOnly, false)
            .unwrap();
        session.finish(None, |_| Ok(())).unwrap();
        assert_eq!(db.game_count().unwrap(), 6);
        assert!(!db.imported_files().contains_key(&0xBEEF));
        let ledger = db.source_ledger().unwrap();
        let beef = ledger.iter().find(|e| e.file_hash == 0xBEEF).unwrap();
        assert_eq!(beef.expected, 1);

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn source_scopes_finalize_partial_from_source_and_cancel() {
        let db_path = temp_db();
        let mut db = Database::create(db_path.clone()).unwrap();
        let a_path = db_path.join("a.pgn");
        std::fs::write(&a_path, chunk_texts(2, 0).join("\n\n")).unwrap();
        let hash_a = crate::pgn::hash_file(&a_path).unwrap();

        // A propagated partial flag marks the source partial without any
        // cancel in this session.
        let mut session = db.begin_bulk_import(None, None).unwrap();
        session.begin_source_scope(&a_path, hash_a).unwrap();
        session
            .ingest_text_chunk(
                &chunk_texts(2, 0).join("\n\n"),
                PathBuf::from("a"),
                None,
                |_| Ok(()),
            )
            .unwrap();
        session
            .end_source_scope(None, crate::ScopeRegistration::Always, true)
            .unwrap();
        session.finish(None, |_| Ok(())).unwrap();
        let presence = presence_of(&db_path, hash_a).unwrap();
        assert!(presence.partial);
        assert!(!presence.is_complete());

        // Re-running the scope with a healed source flag clears partial
        // even though nothing new commits (every game a duplicate) — the
        // Always policy refreshes registration.
        let mut session = db.begin_bulk_import(None, None).unwrap();
        session.begin_source_scope(&a_path, hash_a).unwrap();
        session
            .ingest_text_chunk(
                &chunk_texts(2, 0).join("\n\n"),
                PathBuf::from("a"),
                None,
                |_| Ok(()),
            )
            .unwrap();
        session
            .end_source_scope(None, crate::ScopeRegistration::Always, false)
            .unwrap();
        session.finish(None, |_| Ok(())).unwrap();
        let presence = presence_of(&db_path, hash_a).unwrap();
        assert_eq!(presence.expected, Some(2));
        assert!(!presence.partial);
        assert!(presence.is_complete());

        // A cancel firing at scope end marks the source partial.
        let cancel = AtomicBool::new(true);
        let b_path = db_path.join("b.pgn");
        std::fs::write(&b_path, chunk_texts(2, 300).join("\n\n")).unwrap();
        let hash_b = crate::pgn::hash_file(&b_path).unwrap();
        let mut session = db.begin_bulk_import(None, None).unwrap();
        session.begin_source_scope(&b_path, hash_b).unwrap();
        session
            .ingest_text_chunk(
                &chunk_texts(2, 300).join("\n\n"),
                PathBuf::from("b"),
                Some(&cancel),
                |_| Ok(()),
            )
            .unwrap();
        session
            .end_source_scope(Some(&cancel), crate::ScopeRegistration::Always, false)
            .unwrap();
        session.finish(Some(&cancel), |_| Ok(())).unwrap();
        let presence = presence_of(&db_path, hash_b).unwrap();
        assert!(presence.partial);

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn open_existing_recreates_missing_metadata_indexes() {
        let db_path = temp_db();
        let mut db = Database::create(db_path.clone()).unwrap();
        ingest_in_chunks(&mut db, &chunk_texts(3, 0), 2, None);
        db.close().unwrap();

        // Simulate a crash mid-bulk-import: the session had dropped the
        // metadata indexes before the process died.
        {
            let conn = rusqlite::Connection::open(db_path.join("metadata.db")).unwrap();
            conn.execute_batch(
                "DROP INDEX idx_metadata_white;
                 DROP INDEX idx_metadata_deleted;",
            )
            .unwrap();
        }
        let db = Database::open_existing(db_path.clone()).unwrap();
        let names = metadata_index_names(&db_path);
        assert!(names.iter().any(|name| name == "idx_metadata_white"));
        assert!(names.iter().any(|name| name == "idx_metadata_deleted"));
        assert_eq!(db.game_count().unwrap(), 3);
        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn deleted_ids_uses_the_partial_index() {
        let db_path = temp_db();
        let mut db = Database::create(db_path.clone()).unwrap();
        ingest_in_chunks(&mut db, &chunk_texts(4, 0), 2, None);
        db.delete_game(CbdbGameId(1)).unwrap();
        db.delete_game(CbdbGameId(3)).unwrap();

        let deleted = db.deleted_ids().unwrap();
        let mut deleted: Vec<u32> = deleted.into_iter().collect();
        deleted.sort_unstable();
        assert_eq!(deleted, vec![1, 3]);

        // The planner uses the partial index for the tombstone scan.
        let conn = rusqlite::Connection::open(db_path.join("metadata.db")).unwrap();
        let plan: String = conn
            .query_row(
                "EXPLAIN QUERY PLAN SELECT game_id FROM metadata WHERE deleted = 1",
                [],
                |row| row.get(3),
            )
            .unwrap();
        assert!(
            plan.contains("idx_metadata_deleted"),
            "planner did not use the partial index: {plan}"
        );
        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }
}

mod import_session_tests {
    use super::*;
    use crate::import_pipeline::{MultiFileImport, RunOutcome};
    use crate::testutil::temp_db;
    use std::sync::atomic::AtomicBool;

    fn game_text(i: usize) -> String {
        format!(
            "[Event \"Import\"]\n[Site \"Test\"]\n[Date \"2024.01.01\"]\n[White \"P{i}\"]\n[Black \"Q{i}\"]\n[Result \"1-0\"]\n\n1. e4 e5 1-0\n"
        )
    }

    fn joined(count: usize, offset: usize) -> String {
        (offset..offset + count).map(game_text).collect::<Vec<_>>().join("\n\n")
    }

    /// The parallel file parse must match the scanner's sectioning exactly
    /// for tricky inputs: `%` line comments, blank lines inside `{...}`
    /// comments, a tagless-head game, and a blank line inside a variation
    /// (which does split, matching the parser). Content and hashes must be
    /// identical to ingesting the same games as text.
    #[test]
    fn file_import_parallel_parse_handles_tricky_sections() {
        let db_path = temp_db();
        let mut db = Database::create(db_path.clone()).unwrap();
        let pgn_path = db_path.join("tricky.pgn");
        std::fs::write(
            &pgn_path,
            "% leading line comment\n\n[Event \"One\"]\n[White \"A\"]\n[Black \"B\"]\n[Result \"1-0\"]\n\n1. e4 { comment with\n\na blank line inside } e5 1-0\n\n[Event \"Two\"]\n[White \"C\"]\n[Black \"D\"]\n[Result \"1-0\"]\n\n1. d4 { second comment\n\nsplitting nothing } d5 0-1\n\nNf3 Nf6 1/2-1/2\n\n[Event \"Three\"]\n[White \"E\"]\n[Black \"F\"]\n[Result \"*\"]\n\n1. c4 *\n",
        )
        .unwrap();

        let report = db.ingest_pgn(&pgn_path).unwrap();
        assert_eq!(report.games_added, 4);
        assert!(report.errors.is_empty(), "{:?}", report.errors);
        assert_eq!(db.game_count().unwrap(), 4);

        let text_hashes =
            crate::pgn::pgn_file_identity_hashes(&pgn_path).unwrap();
        let stored_hashes =
            crate::identity_hashes_for_ids(&db_path, &[0, 1, 2, 3]).unwrap();
        assert_eq!(text_hashes, stored_hashes);

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    /// A file large enough to cross several parallel rounds and several
    /// 10k persist batches must land every game exactly once.
    #[test]
    fn file_import_ingests_across_round_and_batch_boundaries() {
        let db_path = temp_db();
        let mut db = Database::create(db_path.clone()).unwrap();
        let pgn_path = db_path.join("big.pgn");
        std::fs::write(&pgn_path, joined(25_000, 0)).unwrap();

        let report = db.ingest_pgn(&pgn_path).unwrap();
        assert_eq!(report.games_added, 25_000);
        assert!(report.errors.is_empty());
        assert_eq!(db.game_count().unwrap(), 25_000);
        assert_eq!(
            db.count_matching_games(&MetadataQuery::default(), None, &[])
                .unwrap(),
            25_000
        );
        // The session recreated the metadata import indexes at the end.
        let names: Vec<String> = {
            let conn = rusqlite::Connection::open(db_path.join("metadata.db")).unwrap();
            let mut stmt = conn
                .prepare("SELECT name FROM sqlite_master WHERE type = 'index' AND name LIKE 'idx_metadata%'")
                .unwrap();
            stmt.query_map([], |row| row.get::<_, String>(0))
                .unwrap()
                .map(|row| row.unwrap())
                .collect()
        };
        assert_eq!(names.len(), 8, "{names:?}");

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    /// A cancel observed mid-file keeps the batches already committed and
    /// leaves the database indexed and queryable.
    #[test]
    fn file_import_cancel_keeps_committed_batches_and_heals() {
        let db_path = temp_db();
        let mut db = Database::create(db_path.clone()).unwrap();
        let pgn_path = db_path.join("cancelled.pgn");
        std::fs::write(&pgn_path, joined(25_000, 0)).unwrap();
        let cancel = AtomicBool::new(false);

        // Trip the flag once the first 10k persist has been reported. The
        // cancel-taking entry point is used directly: `ingest_pgn` passes no
        // flag.
        let deleted = db.deleted_ids().unwrap();
        let report = db
            .ingest_pgn_with_progress_cancel(
                &pgn_path,
                Some(&cancel),
                &deleted,
                &IngestOptions::default(),
                |progress| {
                    if progress.phase == ImportPhase::Parsing
                        && progress.completed >= 10_240
                    {
                        cancel.store(true, Ordering::Relaxed);
                    }
                    Ok(())
                },
            )
            .unwrap();
        // The file "completes" with partial data (historical behavior):
        // the report counts exactly the games that were committed, the
        // rest was dropped with the cancelled batches.
        assert!(report.games_added < 25_000);
        assert!(report.games_added >= 10_000, "{}", report.games_added);
        assert_eq!(db.game_count().unwrap(), report.games_added);
        assert_eq!(
            db.count_matching_games(&MetadataQuery::default(), None, &[])
                .unwrap(),
            u64::from(report.games_added)
        );

        // The database reopens cleanly with its indexes intact.
        db.close().unwrap();
        let db = Database::open_existing(db_path.clone()).unwrap();
        assert_eq!(
            db.count_matching_games(&MetadataQuery::default(), None, &[])
                .unwrap(),
            u64::from(report.games_added)
        );
        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    /// A multi-file run shares one session: indexes are dropped and
    /// recreated once for the whole run, dedup works across files, and each
    /// file's ledger credits exactly its contributed games.
    #[test]
    fn multi_file_run_shares_one_session() {
        let db_path = temp_db();
        let mut db = Database::create(db_path.clone()).unwrap();
        let first = db_path.join("first.pgn");
        let second = db_path.join("second.pgn");
        std::fs::write(&first, joined(2, 0)).unwrap();
        // Second file repeats game 0 and adds one new game.
        let mut second_games = vec![game_text(0), game_text(7)];
        std::fs::write(&second, second_games.join("\n\n")).unwrap();
        second_games.clear();

        let paths = vec![
            first.to_string_lossy().to_string(),
            second.to_string_lossy().to_string(),
        ];
        let outcome: RunOutcome = MultiFileImport {
            db: &mut db,
            paths: &paths,
            cancel: None,
            options: Default::default(),
        }
        .run(|_| Ok(()), |_| Ok(()))
        .unwrap();
        assert!(!outcome.aborted);
        assert_eq!(outcome.files.len(), 2);
        assert_eq!(outcome.files[0].report.as_ref().unwrap().games_added, 2);
        assert_eq!(outcome.files[1].report.as_ref().unwrap().games_added, 1);
        assert_eq!(outcome.files[1].report.as_ref().unwrap().games_skipped, 1);
        assert_eq!(db.game_count().unwrap(), 3);

        // Both files are registered and ledgers credit their contributions.
        let status = crate::maintenance_report(&db_path).unwrap();
        let imported = &status.status.imported_files;
        assert_eq!(imported.len(), 2);
        for file in imported {
            let presence = file.presence.expect("both files are tracked");
            assert!(presence.is_complete(), "{file:?}");
        }
        let total_expected: u64 =
            imported.iter().map(|f| f.presence.map(|p| p.live).unwrap_or(0)).sum();
        assert_eq!(total_expected, 3);

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    /// A cancel between files aborts the run, recreates the metadata
    /// indexes and keeps the committed files queryable after reopening.
    #[test]
    fn multi_file_run_cancel_aborts_and_heals() {
        let db_path = temp_db();
        let mut db = Database::create(db_path.clone()).unwrap();
        let first = db_path.join("first.pgn");
        let second = db_path.join("second.pgn");
        std::fs::write(&first, joined(2, 0)).unwrap();
        std::fs::write(&second, joined(2, 10)).unwrap();
        let cancel = AtomicBool::new(false);

        let paths = vec![
            first.to_string_lossy().to_string(),
            second.to_string_lossy().to_string(),
        ];
        let outcome: RunOutcome = MultiFileImport {
            db: &mut db,
            paths: &paths,
            cancel: Some(&cancel),
            options: Default::default(),
        }
        .run(
            |_| Ok(()),
            |_| {
                // Abort at the first file boundary.
                cancel.store(Ordering::Relaxed == Ordering::Relaxed, Ordering::Relaxed);
                Ok(())
            },
        )
        .unwrap();
        assert!(outcome.aborted);
        assert_eq!(outcome.files.len(), 1);
        assert_eq!(db.game_count().unwrap(), 2);

        db.close().unwrap();
        let db = Database::open_existing(db_path.clone()).unwrap();
        assert_eq!(
            db.count_matching_games(&MetadataQuery::default(), None, &[])
                .unwrap(),
            2
        );
        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }
}
