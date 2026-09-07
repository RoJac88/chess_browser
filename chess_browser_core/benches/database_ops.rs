use std::path::PathBuf;

use chess_browser_core::{
    AnnotatedGame, AnnotatedMove, CbdbGameId, Database, GameEdit, GameTags, ListParams,
    MetadataQuery, PgnDatabase,
};
use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};

const EXAMPLE_PGN: &str = include_str!("../../example.pgn");

const STANDARD_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
const BERLIN_FEN: &str = "r1bqkbnr/pppp1ppp/2n5/1B2p3/4P3/5N2/PPPP1PPP/RNBQK2R b KQkq - 3 3";

fn new_game_tags() -> GameTags {
    GameTags {
        white: Some("Alice".into()),
        black: Some("Bob".into()),
        event: Some("Benchmark".into()),
        site: Some("Test".into()),
        ..Default::default()
    }
}

fn new_game_annotations() -> AnnotatedGame {
    AnnotatedGame {
        initial_comment: None,
        initial_tags: vec![],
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
            AnnotatedMove {
                san: "Nf3".into(),
                uci: "g1f3".into(),
                nags: vec![],
                comment: None,
                tags: vec![],
                variations: vec![],
            },
            AnnotatedMove {
                san: "Nc6".into(),
                uci: "b8c6".into(),
                nags: vec![],
                comment: None,
                tags: vec![],
                variations: vec![],
            },
        ],
    }
}

fn setup_cbdb() -> (tempfile::TempDir, Database) {
    let dir = tempfile::tempdir().unwrap();
    let mut db = Database::open(dir.path().to_path_buf()).unwrap();
    let pgn_path = dir.path().join("games.pgn");
    std::fs::write(&pgn_path, EXAMPLE_PGN).unwrap();
    db.ingest_pgn(&pgn_path).unwrap();
    db.close().unwrap();
    let db = Database::open(dir.path().to_path_buf()).unwrap();
    (dir, db)
}

fn setup_pgn() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("games.pgn");
    std::fs::write(&path, EXAMPLE_PGN).unwrap();
    (dir, path)
}

fn game_count_cbdb(db: &Database) -> u32 {
    db.game_count().unwrap()
}

// ─── CBDB: Load ──────────────────────────────────────────────────────────────

fn bench_cbdb_load(c: &mut Criterion) {
    let (dir, _db) = setup_cbdb();
    let db_path = dir.path().to_path_buf();

    c.bench_function("cbdb_load", |b| {
        b.iter(|| {
            let db = Database::open(db_path.clone()).unwrap();
            let _count = db.game_count().unwrap();
            db.close().unwrap();
        });
    });
}

// ─── PGN: Load ───────────────────────────────────────────────────────────────

fn bench_pgn_load(c: &mut Criterion) {
    let (_dir, pgn_path) = setup_pgn();

    c.bench_function("pgn_load", |b| {
        b.iter(|| {
            let db = PgnDatabase::open(&pgn_path).unwrap();
            let _count = db.game_count();
        });
    });
}

// ─── CBDB: Read Game ─────────────────────────────────────────────────────────

fn bench_cbdb_read_game(c: &mut Criterion) {
    let (_dir, db) = setup_cbdb();
    let count = game_count_cbdb(&db);

    c.bench_with_input(
        BenchmarkId::new("cbdb_read_game", count),
        &count,
        |b, &count| {
            b.iter(|| {
                let id = CbdbGameId(count / 2);
                let _info = db.get_game(id).unwrap();
            });
        },
    );
}

// ─── PGN: Read Game ──────────────────────────────────────────────────────────

fn bench_pgn_read_game(c: &mut Criterion) {
    let (_dir, pgn_path) = setup_pgn();
    let db = PgnDatabase::open(&pgn_path).unwrap();
    let count = db.game_count();

    c.bench_with_input(
        BenchmarkId::new("pgn_read_game", count),
        &count,
        |b, &count| {
            b.iter(|| {
                let idx = count / 2;
                let _info = db.get_game(idx).unwrap();
            });
        },
    );
}

// ─── CBDB: Edit Game ─────────────────────────────────────────────────────────

fn bench_cbdb_edit_game(c: &mut Criterion) {
    let (_dir, db) = setup_cbdb();
    let count = game_count_cbdb(&db);
    let id = CbdbGameId(count / 2);
    let tags = new_game_tags();
    let annotations = new_game_annotations();

    c.bench_function("cbdb_edit_game", |b| {
        b.iter(|| {
            // Use a different id each time so we don't no-op on "no change detected".
            // The benchmark measures the cost of the save path including change detection.
            let mut db = Database::open(_dir.path().to_path_buf()).unwrap();
            db.save_game(id, &tags, &[], &annotations).unwrap();
            db.close().unwrap();
        });
    });
}

// ─── PGN: Edit Game ──────────────────────────────────────────────────────────

fn bench_pgn_edit_game(c: &mut Criterion) {
    let (_dir, pgn_path) = setup_pgn();

    c.bench_function("pgn_edit_game", |b| {
        b.iter_with_setup(
            || {
                let db = PgnDatabase::open(&pgn_path).unwrap();
                let edit = GameEdit {
                    raw_tags: vec![],
                    tags: new_game_tags(),
                    annotations: new_game_annotations(),
                };
                (db, edit)
            },
            |(mut db, edit)| {
                db.save_game(0, &edit).unwrap();
            },
        );
    });
}

// ─── CBDB: Create Game ───────────────────────────────────────────────────────

fn bench_cbdb_create_game(c: &mut Criterion) {
    let (dir, _db) = setup_cbdb();
    let db_path = dir.path().to_path_buf();
    let tags = new_game_tags();
    let annotations = new_game_annotations();

    c.bench_function("cbdb_create_game", |b| {
        b.iter_with_setup(
            || Database::open(db_path.clone()).unwrap(),
            |mut db| {
                db.create_game(STANDARD_FEN, &tags, &[], &annotations)
                    .unwrap();
                db.close().unwrap();
            },
        );
    });
}

// ─── PGN: Create Game ────────────────────────────────────────────────────────

fn bench_pgn_create_game(c: &mut Criterion) {
    let (_dir, pgn_path) = setup_pgn();
    let tags = new_game_tags();
    let annotations = new_game_annotations();

    c.bench_function("pgn_create_game", |b| {
        b.iter_with_setup(
            || {
                std::fs::write(&pgn_path, EXAMPLE_PGN).unwrap();
                PgnDatabase::open(&pgn_path).unwrap()
            },
            |mut db| {
                db.create_game(STANDARD_FEN, &tags, &[], &annotations).unwrap();
            },
        );
    });
}

// ─── CBDB: Delete Game (soft delete + purge) ────────────────────────────────

fn bench_cbdb_delete_game(c: &mut Criterion) {
    let (dir, _db) = setup_cbdb();
    let db_path = dir.path().to_path_buf();
    let count = {
        let db = Database::open(db_path.clone()).unwrap();
        let c = db.game_count().unwrap();
        db.close().unwrap();
        c
    };

    c.bench_function("cbdb_delete_game", |b| {
        b.iter_with_setup(
            || {
                // Reset DB to fresh state each iteration
                let _ = std::fs::remove_dir_all(&db_path);
                let mut db = Database::open(db_path.clone()).unwrap();
                let pgn_path = db_path.join("games.pgn");
                std::fs::write(&pgn_path, EXAMPLE_PGN).unwrap();
                db.ingest_pgn(&pgn_path).unwrap();
                db.close().unwrap();
                let db = Database::open(db_path.clone()).unwrap();
                (db, count)
            },
            |(db, count)| {
                db.delete_game(CbdbGameId(count - 1)).unwrap();
            },
        );
    });
}

// ─── PGN: Delete Game (hard delete) ─────────────────────────────────────────

fn bench_pgn_delete_game(c: &mut Criterion) {
    let (_dir, pgn_path) = setup_pgn();

    c.bench_function("pgn_delete_game", |b| {
        b.iter_with_setup(
            || {
                std::fs::copy(&pgn_path, pgn_path.with_extension("pgn.bak")).unwrap();
                let db = PgnDatabase::open(&pgn_path).unwrap();
                let count = db.game_count();
                (db, count)
            },
            |(db, count)| {
                drop(db);
                // Restore original file and reopen so delete works on fresh state
                let mut db = PgnDatabase::open(&pgn_path).unwrap();
                db.delete_game(count - 1).unwrap();
                // Restore for next iteration
                std::fs::copy(pgn_path.with_extension("pgn.bak"), &pgn_path).unwrap();
                let _ = std::fs::remove_file(pgn_path.with_extension("pgn.bak"));
            },
        );
    });
}

// ─── CBDB: Ingest PGN ────────────────────────────────────────────────────────

fn bench_cbdb_ingest_pgn(c: &mut Criterion) {
    let (dir, _db) = setup_cbdb();
    let db_path = dir.path().to_path_buf();
    let pgn_path = dir.path().join("ingest_bench.pgn");
    std::fs::write(&pgn_path, EXAMPLE_PGN).unwrap();

    c.bench_function("cbdb_ingest_pgn", |b| {
        b.iter_with_setup(
            || {
                // Fresh DB each time so dedup doesn't skip everything
                let bench_db_path = db_path.join("ingest_iter");
                let _ = std::fs::remove_dir_all(&bench_db_path);
                let db = Database::open(bench_db_path.clone()).unwrap();
                db.close().unwrap();
                (bench_db_path, pgn_path.clone())
            },
            |(bench_db_path, pgn_path)| {
                let mut db = Database::open(bench_db_path).unwrap();
                db.ingest_pgn(&pgn_path).unwrap();
                db.close().unwrap();
            },
        );
    });
}

// ─── CBDB: Chunked ingest (transfer-style) ───────────────────────────────────

/// Games per extraction chunk in the game-transfer worker.
const BULK_BENCH_CHUNK: usize = 512;
/// Unique single-move games per bench iteration: enough chunks that the
/// per-chunk metadata index rebuilds are visible against the bulk session.
const BULK_BENCH_GAMES: usize = 4_000;

/// `count` unique-identity games joined as one PGN payload.
fn bench_games_pgn(count: usize, offset: usize) -> String {
    (offset..offset + count)
        .map(|i| {
            format!(
                "[Event \"Bench\"]\n[White \"P{i}\"]\n[Black \"Q{i}\"]\n[Result \"1-0\"]\n\n1. e4 e5 Nf3 Nc6 1-0\n"
            )
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

fn bulk_bench_chunks() -> Vec<String> {
    (0..BULK_BENCH_GAMES)
        .step_by(BULK_BENCH_CHUNK)
        .map(|offset| bench_games_pgn(BULK_BENCH_CHUNK.min(BULK_BENCH_GAMES - offset), offset))
        .collect()
}

fn bench_cbdb_ingest_chunked_separate(c: &mut Criterion) {
    let chunks = bulk_bench_chunks();
    c.bench_function("cbdb_ingest_chunked_separate", |b| {
        b.iter_with_setup(
            || {
                let path = std::env::temp_dir().join(format!(
                    "cbdb-bench-chunked-separate-{}",
                    std::process::id()
                ));
                let _ = std::fs::remove_dir_all(&path);
                (path, chunks.clone())
            },
            |(path, chunks)| {
                let mut db = Database::open(path.clone()).unwrap();
                // Per-chunk text ingest: the pre-session transfer behavior —
                // every chunk drops and rebuilds the metadata indexes over
                // the whole growing table.
                for chunk in &chunks {
                    db.ingest_pgn_text_with_progress(chunk, PathBuf::from("bench"), None, |_| Ok(()))
                        .unwrap();
                }
                db.close().unwrap();
                std::fs::remove_dir_all(&path).unwrap();
            },
        );
    });
}

fn bench_cbdb_ingest_chunked_session(c: &mut Criterion) {
    let chunks = bulk_bench_chunks();
    c.bench_function("cbdb_ingest_chunked_session", |b| {
        b.iter_with_setup(
            || {
                let path = std::env::temp_dir().join(format!(
                    "cbdb-bench-chunked-session-{}",
                    std::process::id()
                ));
                let _ = std::fs::remove_dir_all(&path);
                (path, chunks.clone())
            },
            |(path, chunks)| {
                let mut db = Database::open(path.clone()).unwrap();
                let mut session = db.begin_bulk_import(None, None).unwrap();
                for chunk in &chunks {
                    session
                        .ingest_text_chunk(chunk, PathBuf::from("bench"), None, |_| Ok(()))
                        .unwrap();
                }
                session.finish(None, |_| Ok(())).unwrap();
                db.close().unwrap();
                std::fs::remove_dir_all(&path).unwrap();
            },
        );
    });
}

/// File import through the bulk session (the transfer-shaped alternative to
/// the chunked benches above): one hash+scan pass with section offsets, then
/// the parallel parse rounds.
fn bench_cbdb_ingest_file_session(c: &mut Criterion) {
    let games = bulk_bench_chunks().join("\n\n");
    c.bench_function("cbdb_ingest_file_session", |b| {
        b.iter_with_setup(
            || {
                let path = std::env::temp_dir().join(format!(
                    "cbdb-bench-file-session-{}",
                    std::process::id()
                ));
                let _ = std::fs::remove_dir_all(&path);
                std::fs::create_dir_all(&path).unwrap();
                let pgn = path.join("bench.pgn");
                std::fs::write(&pgn, &games).unwrap();
                (path, pgn)
            },
            |(path, pgn)| {
                let mut db = Database::open(path.clone()).unwrap();
                db.ingest_pgn(&pgn).unwrap();
                db.close().unwrap();
                std::fs::remove_dir_all(&path).unwrap();
            },
        );
    });
}

// ─── CBDB: Load Game View ────────────────────────────────────────────────────

fn bench_cbdb_load_game_view(c: &mut Criterion) {
    let (_dir, db) = setup_cbdb();
    let count = game_count_cbdb(&db);

    c.bench_with_input(
        BenchmarkId::new("cbdb_load_game_view", count),
        &count,
        |b, &count| {
            b.iter(|| {
                let _view = chess_browser_core::load_game_view(&db, CbdbGameId(count / 2)).unwrap();
            });
        },
    );
}

// ─── PGN: Load Game View ─────────────────────────────────────────────────────

fn bench_pgn_load_game_view(c: &mut Criterion) {
    let (_dir, pgn_path) = setup_pgn();
    let db = PgnDatabase::open(&pgn_path).unwrap();
    let count = db.game_count();

    c.bench_with_input(
        BenchmarkId::new("pgn_load_game_view", count),
        &count,
        |b, &count| {
            b.iter(|| {
                let _view = db.load_game_view(count / 2).unwrap();
            });
        },
    );
}

// ─── CBDB: List Games ────────────────────────────────────────────────────────

fn bench_cbdb_list_games(c: &mut Criterion) {
    let (_dir, db) = setup_cbdb();
    let count = game_count_cbdb(&db);

    c.bench_with_input(
        BenchmarkId::new("cbdb_list_games", count),
        &count,
        |b, _| {
            b.iter(|| {
                let _games = db.list_games().unwrap();
            });
        },
    );
}

// ─── CBDB: List Players ──────────────────────────────────────────────────────

fn bench_cbdb_list_players(c: &mut Criterion) {
    let (_dir, db) = setup_cbdb();
    let count = game_count_cbdb(&db);

    c.bench_with_input(
        BenchmarkId::new("cbdb_list_players", count),
        &count,
        |b, _| {
            b.iter(|| {
                let _players = db.list_players().unwrap();
            });
        },
    );
}

// ─── CBDB: List Events ───────────────────────────────────────────────────────

fn bench_cbdb_list_events(c: &mut Criterion) {
    let (_dir, db) = setup_cbdb();
    let count = game_count_cbdb(&db);

    c.bench_with_input(
        BenchmarkId::new("cbdb_list_events", count),
        &count,
        |b, _| {
            b.iter(|| {
                let _events = db.list_events().unwrap();
            });
        },
    );
}

// ─── CBDB: Search by Position ────────────────────────────────────────────────

fn bench_cbdb_search_position(c: &mut Criterion) {
    let (_dir, mut db) = setup_cbdb();
    let count = game_count_cbdb(&db);

    c.bench_with_input(
        BenchmarkId::new("cbdb_search_position", count),
        &count,
        |b, _| {
            b.iter(|| {
                let matches = std::cell::Cell::new(0u64);
                let n = db
                    .for_each_position_match(BERLIN_FEN, |_m| {
                        matches.set(matches.get() + 1);
                        Ok(())
                    })
                    .unwrap();
                let _ = (n, matches.get());
            });
        },
    );
}

// ─── CBDB: Search by Metadata ────────────────────────────────────────────────

fn bench_cbdb_search_metadata(c: &mut Criterion) {
    let (_dir, db) = setup_cbdb();
    let count = game_count_cbdb(&db);
    let query = MetadataQuery {
        white: Some("Magnus Carlsen".into()),
        ..Default::default()
    };

    c.bench_with_input(
        BenchmarkId::new("cbdb_search_metadata", count),
        &count,
        |b, _| {
            b.iter(|| {
                let _results = db.matching_game_ids(&query, true).unwrap();
            });
        },
    );
}

// ─── CBDB: Paged Listing ─────────────────────────────────────────────────────

fn bench_cbdb_list_games_page(c: &mut Criterion) {
    let (_dir, db) = setup_cbdb();
    let count = game_count_cbdb(&db);
    let query = MetadataQuery::default();

    c.bench_with_input(
        BenchmarkId::new("cbdb_list_games_page", count),
        &count,
        |b, _| {
            b.iter(|| {
                let (_total, _page) = db
                    .list_games_page(
                        &query,
                        ListParams {
                            sort: "id",
                            descending: false,
                            offset: 0,
                            limit: 50,
                            include_total: true,
                        },
                    )
                    .unwrap();
            });
        },
    );
}

criterion_group!(
    benches,
    bench_cbdb_load,
    bench_pgn_load,
    bench_cbdb_read_game,
    bench_pgn_read_game,
    bench_cbdb_edit_game,
    bench_pgn_edit_game,
    bench_cbdb_create_game,
    bench_pgn_create_game,
    bench_cbdb_delete_game,
    bench_pgn_delete_game,
    bench_cbdb_ingest_pgn,
    bench_cbdb_ingest_chunked_separate,
    bench_cbdb_ingest_chunked_session,
    bench_cbdb_ingest_file_session,
    bench_cbdb_load_game_view,
    bench_pgn_load_game_view,
    bench_cbdb_list_games,
    bench_cbdb_list_players,
    bench_cbdb_list_events,
    bench_cbdb_search_position,
    bench_cbdb_search_metadata,
    bench_cbdb_list_games_page,
);

criterion_main!(benches);
