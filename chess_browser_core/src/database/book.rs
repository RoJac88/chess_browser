//! Opening-book statistics: per-continuation aggregates for one position.
//!
//! The exact position index answers "which games contain this position"
//! without scanning `games.dat`. This module streams those deduplicated
//! game ids, replays each matched game's stored mainline up to the game's
//! first occurrence of the position, and aggregates the move actually
//! played from there: game counts, result distribution, the average rating
//! of the players who played the move, and the FIDE performance rating.
//!
//! The scan is deliberately *lenient*: unlike the search paths it never
//! triggers [`Database::ensure_indexes_current`], so a dirty or partially
//! updated index is browsed as-is instead of blocking on a full rebuild.
//! Stale postings (games whose mainline changed since they were indexed)
//! are dropped by the tombstone machinery when possible and by replay
//! verification in all cases: a game whose replay never reaches the queried
//! position hash is skipped.
//!
//! Counting semantics: a game that contains the position more than once
//! (repetition or in-game transposition) is counted exactly once — the
//! first occurrence in the game wins, which makes the chosen continuation
//! deterministic for such games and keeps totals honest ("number of games",
//! not "number of occurrences"). Only mainline moves are aggregated:
//! variations are not indexed.
//!
//! The replay cost scales with matched games, so large scans batch their
//! metadata lookups (≤900-id `IN` queries) and fan the read/replay work out
//! across worker threads above [`BOOK_SCAN_PARALLEL_MIN_POSTINGS`]; the
//! coordinator dedups the streamed ids first, and the per-move tallies are
//! commutative sums, so the parallel result is identical to the sequential
//! one.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;

use super::*;

/// Standard initial position FEN (mirrors the metadata classifier).
pub const BOOK_START_FEN: &str =
    "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

/// Minimum number of matched postings before the replay fans out across
/// worker threads; below this the single-threaded path avoids pool setup.
const BOOK_SCAN_PARALLEL_MIN_POSTINGS: usize = 25_000;
/// Cap on concurrent replay workers during a book scan (matches the index
/// rebuild worker cap).
const BOOK_SCAN_MAX_WORKERS: usize = 8;
/// Postings per dispatched batch: big enough that per-batch metadata
/// queries amortize, small enough that round-robin dispatch stays balanced.
/// Also the cooperative-cancellation granularity for book scans.
const BOOK_SCAN_BATCH_SIZE: usize = 2_000;

fn check_cancelled(cancel: Option<&AtomicBool>) -> Result<()> {
    if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
        return Err(crate::ChessBrowserError::Cancelled);
    }
    Ok(())
}

/// Aggregate statistics for one continuation move of a position.
#[derive(Debug, Clone, serde::Serialize)]
pub struct BookMoveStats {
    /// UCI of the continuation move (`"e2e4"`, promotion appended).
    pub uci: String,
    /// SAN of the move in the queried position (`"e4"`, `"O-O"`, `"+"/"#"`
    /// included; no move numbers or annotations).
    pub san: String,
    /// Games in which this move was played from the position (each game
    /// counted once).
    pub games: u64,
    pub white_wins: u64,
    pub draws: u64,
    pub black_wins: u64,
    /// Games with an unknown result (`"*"`): counted here and in `games`,
    /// excluded from the W/D/L distribution and from performance ratings.
    pub unknown: u64,
    /// Average Elo of the players who played this move (the mover's own
    /// rating in each game), rounded to the nearest point. `None` when no
    /// contributing game carries a rating for the mover.
    pub avg_rating: Option<u16>,
    /// FIDE performance rating: `avg_rating + dp(p)` where `p` is the
    /// mover's score (win = 1, draw = ½) over the decided games of this
    /// move. `None` without rated games or without decided games.
    pub performance: Option<i32>,
}

/// Aggregated book data for one position: totals across every continuation
/// plus the per-move rows, sorted by game count (descending).
#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct BookPositionStats {
    /// Distinct non-deleted games that reach this position. Equal to the sum
    /// of the per-move `games` counts.
    pub total_games: u64,
    pub white_wins: u64,
    pub draws: u64,
    pub black_wins: u64,
    pub unknown: u64,
    /// Average rating of the movers across all contributing games.
    pub avg_rating: Option<u16>,
    /// FIDE performance rating of the position as a whole.
    pub performance: Option<i32>,
    /// Per-move rows, sorted by `games` descending (ties broken by UCI) and
    /// truncated to the requested `max_moves`. Totals always cover the full
    /// position, not just the truncated rows.
    pub moves: Vec<BookMoveStats>,
}

/// `(white_elo, black_elo)` per game id.
pub type GameRatings = HashMap<u32, (Option<u16>, Option<u16>)>;

/// A reference-database game cited by the engine analysis (e.g. a notable
/// game in the analysed opening).
#[derive(
    Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, specta::Type,
)]
pub struct ReferenceGame {
    pub game_id: u32,
    pub white: String,
    pub black: String,
    pub white_elo: Option<u16>,
    pub black_elo: Option<u16>,
    pub event: Option<String>,
    pub year: Option<u16>,
    /// PGN result token (`1-0`, `0-1`, `1/2-1/2`, `*`).
    pub result: String,
    /// The game's moves (UCI) from the queried position to its end.
    pub continuation: Vec<String>,
}

impl ReferenceGame {
    pub(crate) fn from_tags(game_id: u32, tags: &GameTags, continuation: Vec<String>) -> Self {
        Self {
            game_id,
            white: tags.white.clone().unwrap_or_else(|| "?".into()),
            black: tags.black.clone().unwrap_or_else(|| "?".into()),
            white_elo: tags.white_elo,
            black_elo: tags.black_elo,
            event: tags.event.clone().filter(|e| !e.trim().is_empty() && e != "?"),
            year: tags.date.and_then(|d| d.year),
            result: tags
                .result
                .map(|r| r.as_pgn_str().to_string())
                .unwrap_or_else(|| "*".into()),
            continuation,
        }
    }

    /// One-line citation: `White (2780) – Black (2750), Event 2014, 1-0`.
    pub fn citation(&self) -> String {
        let player = |name: &str, elo: Option<u16>| match elo {
            Some(elo) => format!("{name} ({elo})"),
            None => name.to_string(),
        };
        let mut out = format!(
            "{} – {}",
            player(&self.white, self.white_elo),
            player(&self.black, self.black_elo)
        );
        match (&self.event, self.year) {
            (Some(event), Some(year)) => out.push_str(&format!(", {event} {year}")),
            (Some(event), None) => out.push_str(&format!(", {event}")),
            (None, Some(year)) => out.push_str(&format!(", {year}")),
            (None, None) => {}
        }
        out.push_str(&format!(", {}", self.result));
        out
    }
}

/// On-disk usability of the position index for book queries. Reported
/// without opening a rebuild path, so the caller decides whether to browse
/// stale data or ask for a rebuild first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub enum BookIndexState {
    /// The exact index has at least one segment and no staleness flags.
    Ready,
    /// Games were edited but not yet re-indexed; results are missing their
    /// new continuations until the incremental sync runs.
    Stale {
        /// Number of game ids queued for incremental re-indexing.
        pending: u64,
    },
    /// A full-rebuild marker flags the exact index; the stored postings may
    /// be arbitrarily out of date.
    Dirty,
    /// The exact index has no segments (nothing was ever indexed).
    Missing,
}

/// Point-in-time usability of the exact position index for book queries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct BookIndexStatus {
    pub state: BookIndexState,
    /// Segments currently active in the exact index.
    pub exact_segments: usize,
    /// Total game records in the database (including soft-deleted ones).
    pub game_count: u64,
    /// True when the `START_FEN` fast path is usable (v5 columns backfilled).
    /// When false the tab must show the hard-block backfill loader instead
    /// of querying.
    pub book_start_ready: bool,
}

/// FIDE performance-rating conversion table: rating difference `dp` for a
/// percentage score `p` rounded to the nearest hundredth, from the FIDE
/// Rating Regulations conversion table. Indexed by `(p * 100) as usize`;
/// symmetric around p = 0.5 (dp = 0) with ±800 at the extremes.
const FIDE_DP_TABLE: [i32; 101] = [
    -800, -677, -589, -538, -501, -470, -444, -422, -401, -383, // 0.00-0.09
    -366, -351, -336, -322, -309, -296, -284, -273, -262, -251, // 0.10-0.19
    -240, -230, -220, -211, -202, -193, -184, -175, -166, -158, // 0.20-0.29
    -149, -141, -133, -125, -117, -110, -102, -95, -87, -80, // 0.30-0.39
    -72, -65, -57, -50, -43, -36, -29, -21, -14, -7, // 0.40-0.49
    0, // 0.50
    7, 14, 21, 29, 36, 43, 50, 57, 65, 72, // 0.51-0.60
    80, 87, 95, 102, 110, 117, 125, 133, 141, 149, // 0.61-0.70
    158, 166, 175, 184, 193, 202, 211, 220, 230, 240, // 0.71-0.80
    251, 262, 273, 284, 296, 309, 322, 336, 351, 366, // 0.81-0.90
    383, 401, 422, 444, 470, 501, 538, 589, 677, 800, // 0.91-1.00
];

/// Running per-move tally while streaming postings.
#[derive(Default, PartialEq, Eq, Debug)]
struct MoveAggregate {
    games: u64,
    white_wins: u64,
    draws: u64,
    black_wins: u64,
    unknown: u64,
    rating_sum: u64,
    rated_games: u64,
}

impl MoveAggregate {
    fn fold(&mut self, other: &Self) {
        self.games += other.games;
        self.white_wins += other.white_wins;
        self.draws += other.draws;
        self.black_wins += other.black_wins;
        self.unknown += other.unknown;
        self.rating_sum += other.rating_sum;
        self.rated_games += other.rated_games;
    }

    fn avg_rating(&self) -> Option<u16> {
        // Round-half-up mean; `checked_div` yields None when no game is rated.
        let total = self.rating_sum.checked_add(self.rated_games / 2)?;
        let avg = total.checked_div(self.rated_games)?;
        Some(avg as u16)
    }

    /// FIDE performance rating from the mover's perspective: score `p` is
    /// the mover's points over decided games, `dp` comes from the
    /// conversion table, and the base is the mover's average rating.
    fn performance(&self, white_to_move: bool) -> Option<i32> {
        let decided = self.white_wins + self.draws + self.black_wins;
        let avg = self.avg_rating()?;
        if decided == 0 {
            return None;
        }
        let mover_wins = if white_to_move {
            self.white_wins
        } else {
            self.black_wins
        };
        let p = (mover_wins as f64 + 0.5 * self.draws as f64) / decided as f64;
        let index = ((p * 100.0).round() as usize).min(FIDE_DP_TABLE.len() - 1);
        Some(avg as i32 + FIDE_DP_TABLE[index])
    }
}

impl Database {
    /// Reports whether the exact position index can serve book queries right
    /// now, and how stale it is when it can. Pure filesystem/state checks:
    /// never opens a rebuild path.
    pub fn book_index_status(&self) -> Result<BookIndexStatus> {
        let exact_segments = self.position_index.segment_count();
        let state = if exact_segments == 0 {
            BookIndexState::Missing
        } else if Self::index_is_dirty(&self.path, IndexKind::Exact) {
            BookIndexState::Dirty
        } else {
            let pending = crate::index_maintenance::read_list(
                &self.path,
                crate::index_maintenance::DIRTY_IDS_FILE,
            )?;
            if pending.is_empty() {
                BookIndexState::Ready
            } else {
                BookIndexState::Stale {
                    pending: pending.len() as u64,
                }
            }
        };
        Ok(BookIndexStatus {
            state,
            exact_segments,
            game_count: self.storage.game_count()? as u64,
            book_start_ready: self.metadata_db.book_start_ready().unwrap_or(false),
        })
    }

    /// Aggregates opening-book statistics for `fen` over every non-deleted
    /// game whose mainline reaches the position, streamed straight from the
    /// exact position index. Never triggers an index rebuild: when the
    /// index is dirty or has pending edits the query is answered from the
    /// segments as they are (see [`Self::book_index_status`]); postings that
    /// no longer describe `fen` are dropped by replay verification.
    ///
    /// `max_moves` bounds the returned per-move rows (totals are unaffected).
    pub fn book_position_stats(&self, fen: &str, max_moves: usize) -> Result<BookPositionStats> {
        self.book_position_stats_with_cancel(fen, max_moves, None)
    }

    /// Cancel-aware variant: `cancel` is polled at batch boundaries (every
    /// [`BOOK_SCAN_BATCH_SIZE`] postings and every metadata chunk) and aborts
    /// with [`crate::ChessBrowserError::Cancelled`]. The Tauri layer swaps
    /// the flag per database path so a newer position supersedes an older
    /// scan during fast scrolling.
    pub fn book_position_stats_with_cancel(
        &self,
        fen: &str,
        max_moves: usize,
        cancel: Option<&AtomicBool>,
    ) -> Result<BookPositionStats> {
        let query = BoardState::new(Some(fen))?;
        let hash = query.hash();
        let white_to_move = query.turn_color() == Color::White;

        // Fast path: the initial position never touches the position index
        // or `games.dat`. One indexed `GROUP BY` over the v5 row columns.
        if fen == BOOK_START_FEN && self.metadata_db.book_start_ready().unwrap_or(false) {
            check_cancelled(cancel)?;
            let aggregates = self.book_start_aggregates(cancel)?;
            return Ok(build_book_stats(
                aggregates,
                &query,
                white_to_move,
                max_moves,
            ));
        }

        let postings = self.collect_book_postings_with_cancel(hash, cancel)?;
        if postings.is_empty() {
            return Ok(build_book_stats(
                HashMap::new(),
                &query,
                white_to_move,
                max_moves,
            ));
        }

        let workers = BOOK_SCAN_MAX_WORKERS
            .min(std::thread::available_parallelism().map_or(1, |n| n.get()));
        let aggregates = if workers > 1 && postings.len() >= BOOK_SCAN_PARALLEL_MIN_POSTINGS {
            self.scan_book_postings_parallel(&postings, hash, white_to_move, workers, cancel)?
        } else {
            replay_book_postings(
                &self.storage,
                &self.metadata_db,
                &postings,
                hash,
                white_to_move,
                cancel,
            )?
        };

        Ok(build_book_stats(aggregates, &query, white_to_move, max_moves))
    }

    /// Folds the indexed `book_start_rows` into per-move tallies. White is
    /// always to move in the initial position, so the mover's Elo is White's.
    fn book_start_aggregates(
        &self,
        cancel: Option<&AtomicBool>,
    ) -> Result<HashMap<String, MoveAggregate>> {
        let rows = self.metadata_db.book_start_rows()?;
        let mut aggregates: HashMap<String, MoveAggregate> = HashMap::new();
        for (index, (uci, result, white_elo)) in rows.into_iter().enumerate() {
            if index % BOOK_SCAN_BATCH_SIZE == 0 {
                check_cancelled(cancel)?;
            }
            let aggregate = aggregates.entry(uci).or_default();
            aggregate.games += 1;
            match result {
                Some(GameResult::WhiteWins) => aggregate.white_wins += 1,
                Some(GameResult::BlackWins) => aggregate.black_wins += 1,
                Some(GameResult::Draw) => aggregate.draws += 1,
                Some(GameResult::Unknown) | None => aggregate.unknown += 1,
            }
            if let Some(elo) = white_elo {
                aggregate.rating_sum += elo as u64;
                aggregate.rated_games += 1;
            }
        }
        Ok(aggregates)
    }

    /// Backfills the v5 book start columns from `games.dat` in id order,
    /// reporting progress and honoring `cancel`. Marks the database ready on
    /// success. Used by the `build-book-cache` maintenance task.
    ///
    /// Each batch commits in one explicit SQLite transaction: without it
    /// every row would fsync in autocommit mode (~10² rows/s on typical
    /// disks, i.e. hours for million-game databases). Per-batch commits
    /// keep cancellation cheap — a cancelled run keeps committed batches
    /// but never sets the ready marker, so a retry repairs the rest.
    pub fn backfill_book_start(
        &self,
        cancel: Option<&AtomicBool>,
        mut on_progress: impl FnMut(u64, u64),
    ) -> Result<u64> {
        const BACKFILL_BATCH: usize = 10_000;
        let count = self.storage.game_count()?;
        let mut done = 0u64;
        let mut batch: Vec<(u32, bool, Option<String>)> = Vec::with_capacity(BACKFILL_BATCH);
        for game in self.storage.iter_all_games()? {
            if done.is_multiple_of(BOOK_SCAN_BATCH_SIZE as u64) {
                check_cancelled(cancel)?;
            }
            let game = game?;
            let first = game.moves.first().cloned();
            let (is_standard, _) = crate::metadata_db::book_start_for_game(
                &game.initial_fen,
                first.as_deref(),
            );
            let stored = if is_standard { first } else { None };
            batch.push((game.id.0, is_standard, stored));
            done += 1;
            if batch.len() >= BACKFILL_BATCH {
                self.flush_backfill_batch(&batch)?;
                batch.clear();
                on_progress(done, count as u64);
            }
        }
        if !batch.is_empty() {
            self.flush_backfill_batch(&batch)?;
        }
        on_progress(done, count as u64);
        self.metadata_db.mark_book_start_backfilled()?;
        Ok(done)
    }

    /// Writes one backfill batch inside a single SQLite transaction.
    fn flush_backfill_batch(&self, batch: &[(u32, bool, Option<String>)]) -> Result<()> {
        let tx = self.metadata_db.begin_transaction()?;
        let entries: Vec<(u32, bool, Option<&str>)> = batch
            .iter()
            .map(|(id, std, first)| (*id, *std, first.as_deref()))
            .collect();
        self.metadata_db.update_book_start_batch(&entries)?;
        tx.commit()
    }

    /// Distinct game ids the exact position index lists for `fen`
    /// (tombstone-filtered, deduplicated, soft-deleted games *included*:
    /// callers filter with [`Self::deleted_game_ids`] when it matters).
    /// Index-only and lenient like every book query: never rebuilds, so a
    /// stale index may still list a game whose mainline changed.
    pub fn position_game_ids(&self, fen: &str, cancel: Option<&AtomicBool>) -> Result<Vec<u32>> {
        let hash = BoardState::new(Some(fen))?.hash();
        self.collect_book_postings_with_cancel(hash, cancel)
    }

    /// Ids of every soft-deleted game.
    pub fn deleted_game_ids(&self) -> Result<std::collections::HashSet<u32>> {
        self.metadata_db.deleted_ids()
    }

    /// `(white_elo, black_elo)` of every non-deleted game among `ids`;
    /// unknown and soft-deleted ids are left out.
    pub fn game_ratings(&self, ids: &[u32]) -> Result<GameRatings> {
        let mut sorted = ids.to_vec();
        sorted.sort_unstable();
        Ok(self
            .metadata_db
            .book_rows(&sorted)?
            .into_iter()
            .filter(|(_, m)| !m.deleted)
            .map(|(id, m)| (id, (m.white_elo, m.black_elo)))
            .collect())
    }

    /// Ids of the non-deleted games whose players are both rated at least
    /// `min_elo`.
    pub fn rated_game_ids(&self, min_elo: u16) -> Result<std::collections::HashSet<u32>> {
        self.metadata_db.ids_with_min_ratings(min_elo)
    }

    /// Game `id` cited from its first occurrence of `fen` on: `None` when it
    /// no longer exists or no longer reaches the position (stale posting).
    pub fn reference_game(&self, id: u32, fen: &str) -> Result<Option<ReferenceGame>> {
        let hash = BoardState::new(Some(fen))?.hash();
        let Some(game) = self.storage.read_game(CbdbGameId(id))? else {
            return Ok(None);
        };
        let Some(ply) = first_match_ply(&game.initial_fen, &game.moves, hash) else {
            return Ok(None);
        };
        let tags = self.metadata_db.get_by_id(id)?.unwrap_or_default();
        let continuation = game.moves[ply as usize..].to_vec();
        Ok(Some(ReferenceGame::from_tags(id, &tags, continuation)))
    }

    /// Streams the exact-index game ids for `hash` with tombstone filtering
    /// and dedup. Index-only work: memory is one byte per game id.
    fn collect_book_postings_with_cancel(
        &self,
        hash: u64,
        cancel: Option<&AtomicBool>,
    ) -> Result<Vec<u32>> {
        let mut counted = vec![false; self.storage.game_count()? as usize];
        let mut ids = Vec::new();
        let tombstones = self.tombstone_filter()?;
        let stream = crate::index_maintenance::FilteredPostings::new(
            self.position_index.query_streaming(hash)?,
            tombstones,
        );
        for (index, posting) in stream.enumerate() {
            if index % BOOK_SCAN_BATCH_SIZE == 0 {
                check_cancelled(cancel)?;
            }
            let posting = posting?;
            let slot = posting.game_id.0 as usize;
            if slot >= counted.len() || counted[slot] {
                continue;
            }
            counted[slot] = true;
            ids.push(posting.game_id.0);
        }
        Ok(ids)
    }

    /// Fans equal-size game-id batches out to worker threads, each owning
    /// private read-only `Storage` + `MetadataDb` handles, and merges the
    /// partial aggregates. Batches are dispatched round-robin and the
    /// per-move tallies are commutative sums, so the result is identical to
    /// the sequential scan.
    fn scan_book_postings_parallel(
        &self,
        ids: &[u32],
        hash: u64,
        white_to_move: bool,
        workers: usize,
        cancel: Option<&AtomicBool>,
    ) -> Result<HashMap<String, MoveAggregate>> {
        // A superseded scan aborts before spawning workers.
        check_cancelled(cancel)?;
        let batches: Vec<Vec<u32>> = ids.chunks(BOOK_SCAN_BATCH_SIZE).map(<[u32]>::to_vec).collect();
        let total_batches = batches.len();

        let (result_tx, result_rx) =
            mpsc::channel::<Result<HashMap<String, MoveAggregate>>>();
        let mut batch_txs = Vec::with_capacity(workers);
        let mut handles = Vec::with_capacity(workers);
        for worker in 0..workers {
            let (batch_tx, batch_rx) = mpsc::channel::<Vec<u32>>();
            let result_tx = result_tx.clone();
            let path = self.path.clone();
            handles.push(
                std::thread::Builder::new()
                    .name(format!("cbdb-book-{worker}"))
                    .spawn(move || book_scan_worker(path, batch_rx, result_tx, hash, white_to_move))?,
            );
            batch_txs.push(batch_tx);
        }
        drop(result_tx);

        for (index, batch) in batches.into_iter().enumerate() {
            // A failed send means the worker already exited with an error
            // reported on the result channel; the drain loop below picks it
            // up, so the dispatch keeps going to the remaining workers.
            let _ = batch_txs[index % workers].send(batch);
        }
        // Dropping the senders lets workers exit once their queues drain.
        drop(batch_txs);

        let mut aggregates: HashMap<String, MoveAggregate> = HashMap::new();
        let mut received = 0usize;
        let mut failure: Option<crate::ChessBrowserError> = None;
        while received < total_batches {
            // Cooperative cancellation while merging: workers finish their
            // current batch but the merged result is discarded.
            if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
                failure = Some(crate::ChessBrowserError::Cancelled);
                break;
            }
            match result_rx.recv() {
                Ok(Ok(partial)) => {
                    for (uci, aggregate) in partial {
                        aggregates.entry(uci).or_default().fold(&aggregate);
                    }
                    received += 1;
                }
                Ok(Err(e)) => {
                    failure = Some(e);
                    break;
                }
                Err(_) => break, // every worker exited
            }
        }
        for handle in handles {
            let _ = handle.join();
        }
        match failure {
            Some(e) => Err(e),
            None => Ok(aggregates),
        }
    }
}

/// Worker body for the parallel book scan: opens private read-only handles
/// once, then processes its game-id batch queue until the coordinator drops
/// it. The first failure is reported on the result channel and the worker
/// stops.
fn book_scan_worker(
    path: PathBuf,
    rx: mpsc::Receiver<Vec<u32>>,
    tx: mpsc::Sender<Result<HashMap<String, MoveAggregate>>>,
    hash: u64,
    white_to_move: bool,
) {
    let storage = match Storage::open_existing(&path) {
        Ok(storage) => storage,
        Err(e) => {
            let _ = tx.send(Err(e));
            return;
        }
    };
    let metadata = match MetadataDb::open_existing(&path) {
        Ok(metadata) => metadata,
        Err(e) => {
            let _ = tx.send(Err(e));
            return;
        }
    };
    for batch in rx {
        match replay_book_postings(&storage, &metadata, &batch, hash, white_to_move, None) {
            Ok(partial) => {
                if tx.send(Ok(partial)).is_err() {
                    return;
                }
            }
            Err(e) => {
                let _ = tx.send(Err(e));
                return;
            }
        }
    }
}

/// Replays the matched game ids against the stored games and aggregates the
/// continuation move played from the queried position (the move after each
/// game's first occurrence of the position). Metadata is fetched in ≤900-id
/// chunks, then each game is read, replayed until its position hash matches
/// the query, and the continuation is tallied; stale postings (edited
/// games, tombstones lost) never reach the queried position and are skipped
/// rather than counted. Shared by the sequential scan and the parallel
/// workers so both paths behave identically.
fn replay_book_postings(
    storage: &Storage,
    metadata: &MetadataDb,
    ids: &[u32],
    hash: u64,
    white_to_move: bool,
    cancel: Option<&AtomicBool>,
) -> Result<HashMap<String, MoveAggregate>> {
    let mut sorted: Vec<u32> = ids.to_vec();
    sorted.sort_unstable();
    // Metadata fetch in ≤900-id chunks would hide cancellation for huge
    // posting lists; poll once up front (per-chunk polling happens below
    // via the per-game batch check).
    check_cancelled(cancel)?;
    let meta = metadata.book_rows(&sorted)?;

    let mut aggregates: HashMap<String, MoveAggregate> = HashMap::new();
    // One pair of file handles for the whole batch instead of an open and
    // close of both files per posting.
    let mut games = storage.reader()?;
    for (index, &game_id) in ids.iter().enumerate() {
        if index % BOOK_SCAN_BATCH_SIZE == 0 {
            check_cancelled(cancel)?;
        }
        // Metadata first: missing or deleted games never cost a record read.
        let Some(game_meta) = meta.get(&game_id) else {
            continue;
        };
        if game_meta.deleted {
            continue;
        }
        let Some(game) = games.read_game(CbdbGameId(game_id))? else {
            continue;
        };

        // Replay until the game's first occurrence of the queried position;
        // anything else is a stale posting and must not skew the counts.
        let Some(ply) = first_match_ply(&game.initial_fen, &game.moves, hash) else {
            continue;
        };
        if ply as usize >= game.moves.len() {
            continue; // queried position is the game's final one: no continuation
        }

        let aggregate = aggregates.entry(game.moves[ply as usize].clone()).or_default();
        aggregate.games += 1;
        match game_meta.result {
            Some(GameResult::WhiteWins) => aggregate.white_wins += 1,
            Some(GameResult::BlackWins) => aggregate.black_wins += 1,
            Some(GameResult::Draw) => aggregate.draws += 1,
            Some(GameResult::Unknown) | None => aggregate.unknown += 1,
        }
        let mover_elo = if white_to_move {
            game_meta.white_elo
        } else {
            game_meta.black_elo
        };
        if let Some(elo) = mover_elo {
            aggregate.rating_sum += elo as u64;
            aggregate.rated_games += 1;
        }
    }
    Ok(aggregates)
}

/// Replays `moves` from `initial_fen` and returns the ply of the game's
/// first occurrence of the position with hash `hash` (0 = initial
/// position), or `None` when the replay never reaches it.
pub(crate) fn first_match_ply(initial_fen: &str, moves: &[String], hash: u64) -> Option<u32> {
    let mut board = match BoardState::new(Some(initial_fen)) {
        Ok(board) => board,
        Err(_) => return None,
    };
    if board.hash() == hash {
        return Some(0);
    }
    for (i, uci) in moves.iter().enumerate() {
        if board.apply_uci(uci).is_err() {
            return None;
        }
        if board.hash() == hash {
            return Some((i + 1) as u32);
        }
    }
    None
}

fn build_book_stats(
    aggregates: HashMap<String, MoveAggregate>,
    query: &BoardState,
    white_to_move: bool,
    max_moves: usize,
) -> BookPositionStats {
    let mut totals = MoveAggregate::default();
    let mut moves = Vec::with_capacity(aggregates.len());
    for (uci, aggregate) in aggregates {
        // SAN is a pure function of the queried position plus the move, so
        // it is generated once per distinct continuation here rather than
        // once per posting during the scan.
        let Ok(san) = query.san_for_uci(&uci) else {
            continue;
        };
        totals.fold(&aggregate);
        moves.push(BookMoveStats {
            avg_rating: aggregate.avg_rating(),
            performance: aggregate.performance(white_to_move),
            uci,
            san,
            games: aggregate.games,
            white_wins: aggregate.white_wins,
            draws: aggregate.draws,
            black_wins: aggregate.black_wins,
            unknown: aggregate.unknown,
        });
    }
    moves.sort_by(|a, b| b.games.cmp(&a.games).then_with(|| a.uci.cmp(&b.uci)));
    moves.truncate(max_moves);

    BookPositionStats {
        total_games: totals.games,
        white_wins: totals.white_wins,
        draws: totals.draws,
        black_wins: totals.black_wins,
        unknown: totals.unknown,
        avg_rating: totals.avg_rating(),
        performance: totals.performance(white_to_move),
        moves,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::temp_db;

    fn ingest(db: &mut Database, db_path: &Path, name: &str, pgn: &str) {
        let path = db_path.join(name);
        std::fs::write(&path, pgn).unwrap();
        let report = db.ingest_pgn(&path).unwrap();
        assert!(report.errors.is_empty(), "{:?}", report.errors);
    }

    fn game_pgn(event: &str, white_elo: Option<u16>, black_elo: Option<u16>, result: &str, movetext: &str) -> String {
        let mut pgn = format!("[Event \"{event}\"]\n[White \"W\"]\n[Black \"B\"]\n");
        if let Some(elo) = white_elo {
            pgn.push_str(&format!("[WhiteElo \"{elo}\"]\n"));
        }
        if let Some(elo) = black_elo {
            pgn.push_str(&format!("[BlackElo \"{elo}\"]\n"));
        }
        pgn.push_str(&format!("[Result \"{result}\"]\n\n{movetext}\n"));
        pgn
    }

    const START_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
    const AFTER_E4_FEN: &str = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1";

    fn move_by<'a>(stats: &'a BookPositionStats, san: &str) -> &'a BookMoveStats {
        stats
            .moves
            .iter()
            .find(|m| m.san == san)
            .unwrap_or_else(|| panic!("move {san} missing from {:?}", stats.moves))
    }

    #[test]
    fn fide_table_matches_known_anchors() {
        let dp = |p: f64| FIDE_DP_TABLE[(p * 100.0) as usize];
        assert_eq!(dp(0.00), -800);
        assert_eq!(dp(0.06), -444);
        assert_eq!(dp(0.25), -193);
        assert_eq!(dp(0.37), -95);
        assert_eq!(dp(0.50), 0);
        assert_eq!(dp(0.55), 36);
        assert_eq!(dp(0.63), 95);
        assert_eq!(dp(0.75), 193);
        assert_eq!(dp(0.94), 444);
        assert_eq!(dp(0.99), 677);
        assert_eq!(dp(1.00), 800);
    }

    #[test]
    fn fide_table_is_symmetric_around_half() {
        for p in 0..=100usize {
            assert_eq!(
                FIDE_DP_TABLE[p],
                -FIDE_DP_TABLE[100 - p],
                "asymmetric at p = {p}"
            );
        }
    }

    #[test]
    fn book_index_status_tracks_missing_ready_stale_and_dirty() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();

        // Created but empty: no segments were ever flushed.
        let status = db.book_index_status().unwrap();
        assert_eq!(status.state, BookIndexState::Missing);
        assert_eq!(status.exact_segments, 0);
        assert_eq!(status.game_count, 0);

        ingest(
            &mut db,
            &db_path,
            "a.pgn",
            &game_pgn("A", Some(2000), Some(1800), "1-0", "1. e4 e5 1-0"),
        );
        let status = db.book_index_status().unwrap();
        assert_eq!(status.state, BookIndexState::Ready);
        assert_eq!(status.exact_segments, 1);
        assert_eq!(status.game_count, 1);

        // A mainline edit queues the game for incremental re-indexing.
        let tags = db.get_game(CbdbGameId(0)).unwrap().unwrap().tags;
        db.save_game_with_initial_fen(
            CbdbGameId(0),
            &tags,
            &[],
            &crate::AnnotatedGame {
                initial_comment: None,
                initial_tags: Vec::new(),
                moves: vec![
                    crate::AnnotatedMove {
                        san: "d4".into(),
                        uci: "d2d4".into(),
                        nags: vec![],
                        comment: None,
                        tags: vec![],
                        variations: vec![],
                    },
                    crate::AnnotatedMove {
                        san: "d5".into(),
                        uci: "d7d5".into(),
                        nags: vec![],
                        comment: None,
                        tags: vec![],
                        variations: vec![],
                    },
                ],
            },
            START_FEN,
        )
        .unwrap();
        assert_eq!(
            db.book_index_status().unwrap().state,
            BookIndexState::Stale { pending: 1 }
        );

        db.mark_indexes_dirty().unwrap();
        assert_eq!(
            db.book_index_status().unwrap().state,
            BookIndexState::Dirty
        );

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn book_stats_count_moves_results_and_ratings() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();
        ingest(
            &mut db,
            &db_path,
            "a.pgn",
            &game_pgn("A", Some(2000), Some(1800), "1-0", "1. e4 e5 1-0"),
        );
        ingest(
            &mut db,
            &db_path,
            "b.pgn",
            &game_pgn("B", Some(1900), Some(2100), "0-1", "1. e4 c5 0-1"),
        );
        ingest(
            &mut db,
            &db_path,
            "c.pgn",
            &game_pgn("C", Some(2000), Some(2000), "1/2-1/2", "1. d4 d5 1/2-1/2"),
        );

        let stats = db.book_position_stats(START_FEN, 10).unwrap();
        assert_eq!(stats.total_games, 3);
        assert_eq!(stats.white_wins, 1);
        assert_eq!(stats.draws, 1);
        assert_eq!(stats.black_wins, 1);
        assert_eq!(stats.unknown, 0);
        // Movers are all white: (2000 + 1900 + 2000) / 3.
        assert_eq!(stats.avg_rating, Some(1967));
        assert_eq!(stats.performance, Some(1967)); // p = 0.5 -> dp 0

        // Sorted by games descending.
        assert_eq!(stats.moves.len(), 2);
        assert_eq!(stats.moves[0].san, "e4");
        assert_eq!(stats.moves[1].san, "d4");

        let e4 = move_by(&stats, "e4");
        assert_eq!(e4.uci, "e2e4");
        assert_eq!(e4.games, 2);
        assert_eq!(e4.white_wins, 1);
        assert_eq!(e4.black_wins, 1);
        assert_eq!(e4.avg_rating, Some(1950));
        assert_eq!(e4.performance, Some(1950)); // p = 0.5 -> dp 0

        let d4 = move_by(&stats, "d4");
        assert_eq!(d4.games, 1);
        assert_eq!(d4.draws, 1);
        assert_eq!(d4.avg_rating, Some(2000));
        assert_eq!(d4.performance, Some(2000));

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn book_stats_flip_perspective_for_black_to_move() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();
        ingest(
            &mut db,
            &db_path,
            "a.pgn",
            &game_pgn("A", Some(2000), Some(1800), "1-0", "1. e4 e5 1-0"),
        );
        ingest(
            &mut db,
            &db_path,
            "b.pgn",
            &game_pgn("B", Some(1900), Some(2100), "0-1", "1. e4 c5 0-1"),
        );

        let stats = db.book_position_stats(AFTER_E4_FEN, 10).unwrap();
        assert_eq!(stats.total_games, 2);

        // Black lost game A with e5: p = 0 -> dp -800.
        let e5 = move_by(&stats, "e5");
        assert_eq!(e5.games, 1);
        assert_eq!(e5.black_wins, 0);
        assert_eq!(e5.avg_rating, Some(1800));
        assert_eq!(e5.performance, Some(1000));

        // Black won game B with c5: p = 1 -> dp +800.
        let c5 = move_by(&stats, "c5");
        assert_eq!(c5.games, 1);
        assert_eq!(c5.avg_rating, Some(2100));
        assert_eq!(c5.performance, Some(2900));

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn book_stats_count_a_game_once_despite_repetition() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();
        // The initial position recurs at plies 4 and 8; every recurrence is
        // followed by the same move.
        ingest(
            &mut db,
            &db_path,
            "rep.pgn",
            &game_pgn(
                "Rep",
                Some(2000),
                Some(2000),
                "1-0",
                "1. Nf3 Nf6 2. Ng1 Ng8 3. Nf3 Nf6 4. Ng1 Ng8 1-0",
            ),
        );

        let stats = db.book_position_stats(START_FEN, 10).unwrap();
        assert_eq!(stats.total_games, 1);
        assert_eq!(stats.moves.len(), 1);
        assert_eq!(stats.moves[0].san, "Nf3");
        assert_eq!(stats.moves[0].games, 1);

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn book_stats_transposed_repetition_keeps_one_continuation_only() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();
        // The initial position recurs at ply 4, this time followed by a
        // different move. First occurrence wins, so exactly one of the two
        // continuations carries the game.
        ingest(
            &mut db,
            &db_path,
            "trans.pgn",
            &game_pgn(
                "Trans",
                Some(2000),
                Some(2000),
                "1/2-1/2",
                "1. Nf3 Nf6 2. Ng1 Ng8 3. Nc3 Nc6 4. Nb1 Nb8 1/2-1/2",
            ),
        );

        let stats = db.book_position_stats(START_FEN, 10).unwrap();
        assert_eq!(stats.total_games, 1);
        assert_eq!(stats.moves.len(), 1);
        assert!(stats.moves[0].san == "Nf3" || stats.moves[0].san == "Nc3");
        assert_eq!(stats.moves[0].games, 1);

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn book_stats_skip_deleted_games() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();
        ingest(
            &mut db,
            &db_path,
            "a.pgn",
            &game_pgn("A", Some(2000), Some(1800), "1-0", "1. e4 e5 1-0"),
        );
        ingest(
            &mut db,
            &db_path,
            "b.pgn",
            &game_pgn("B", None, None, "1-0", "1. d4 d5 1-0"),
        );
        db.delete_game(CbdbGameId(0)).unwrap();

        let stats = db.book_position_stats(START_FEN, 10).unwrap();
        assert_eq!(stats.total_games, 1);
        assert_eq!(stats.moves.len(), 1);
        assert_eq!(stats.moves[0].san, "d4");
        // The remaining game carries no ratings at all.
        assert_eq!(stats.avg_rating, None);
        assert_eq!(stats.performance, None);

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn book_stats_keep_unknown_results_out_of_performance() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();
        ingest(
            &mut db,
            &db_path,
            "a.pgn",
            &game_pgn("A", Some(2000), Some(1800), "*", "1. e4 e5 *"),
        );

        let stats = db.book_position_stats(START_FEN, 10).unwrap();
        assert_eq!(stats.total_games, 1);
        assert_eq!(stats.unknown, 1);
        let e4 = move_by(&stats, "e4");
        assert_eq!(e4.games, 1);
        assert_eq!(e4.unknown, 1);
        assert_eq!(e4.white_wins + e4.draws + e4.black_wins, 0);
        // The mover is rated, but there is no decided game to score.
        assert_eq!(e4.avg_rating, Some(2000));
        assert_eq!(e4.performance, None);
        assert_eq!(stats.performance, None);

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn book_stats_browse_stale_index_and_recover_after_sync() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();
        ingest(
            &mut db,
            &db_path,
            "a.pgn",
            &game_pgn("A", Some(2000), Some(1800), "1-0", "1. e4 e5 1-0"),
        );
        ingest(
            &mut db,
            &db_path,
            "b.pgn",
            &game_pgn("B", None, None, "1-0", "1. d4 d5 1-0"),
        );

        // Edit game 0's mainline: its old postings are tombstoned, the new
        // ones are not indexed yet, and nothing triggers a rebuild here.
        let tags = db.get_game(CbdbGameId(0)).unwrap().unwrap().tags;
        db.save_game_with_initial_fen(
            CbdbGameId(0),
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

        // Fast path: `START_FEN` aggregates the v5 metadata columns, which
        // the edit updated synchronously — unlike the position index, the
        // metadata query is never stale. Both continuations are visible
        // immediately (c4 from the edit, d4 untouched).
        let stats = db.book_position_stats(START_FEN, 10).unwrap();
        assert_eq!(stats.total_games, 2);
        assert!(stats.moves.iter().any(|m| m.san == "c4"));
        assert!(stats.moves.iter().any(|m| m.san == "d4"));

        // A regular search runs the incremental sync; the delta segment
        // then shows up in the lenient scan too, with no rebuild marker.
        let ids = db.search_position_ids(START_FEN).unwrap();
        assert_eq!(ids.len(), 2);
        assert_eq!(
            db.book_index_status().unwrap().state,
            BookIndexState::Ready
        );
        let stats = db.book_position_stats(START_FEN, 10).unwrap();
        assert_eq!(stats.total_games, 2);
        assert!(stats.moves.iter().any(|m| m.san == "c4"));

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn parallel_scan_matches_sequential_scan() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();
        ingest(
            &mut db,
            &db_path,
            "a.pgn",
            &game_pgn("A", Some(2000), Some(1800), "1-0", "1. e4 e5 2. Nf3 Nc6 1-0"),
        );
        ingest(
            &mut db,
            &db_path,
            "b.pgn",
            &game_pgn("B", Some(1900), Some(2100), "0-1", "1. e4 c5 2. Nf3 d6 0-1"),
        );
        ingest(
            &mut db,
            &db_path,
            "c.pgn",
            &game_pgn("C", Some(2000), Some(2000), "1/2-1/2", "1. d4 d5 2. c4 e6 1/2-1/2"),
        );
        ingest(
            &mut db,
            &db_path,
            "d.pgn",
            &game_pgn(
                "D",
                None,
                None,
                "*",
                "1. Nf3 Nf6 2. Ng1 Ng8 3. Nf3 Nf6 4. Ng1 Ng8 *",
            ),
        );
        db.delete_game(CbdbGameId(3)).unwrap();

        let query = BoardState::new(Some(START_FEN)).unwrap();
        let hash = query.hash();
        let postings = db.collect_book_postings_with_cancel(hash, None).unwrap();
        // No duplicate ids (dedup by first occurrence); the soft-deleted
        // game is still indexed and only filtered out during replay.
        let mut ids: Vec<u32> = postings.clone();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), postings.len());
        assert_eq!(postings.len(), 4);

        let sequential =
            replay_book_postings(&db.storage, &db.metadata_db, &postings, hash, true, None).unwrap();
        let parallel = db
            .scan_book_postings_parallel(&postings, hash, true, 4, None)
            .unwrap();
        assert_eq!(sequential, parallel);

        // The merged aggregates must feed the same final stats either way.
        let via_stats = db.book_position_stats(START_FEN, 50).unwrap();
        assert_eq!(via_stats.total_games, 3);
        assert_eq!(via_stats.moves.len(), 2);

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn book_stats_max_moves_truncates_rows_but_not_totals() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();
        ingest(
            &mut db,
            &db_path,
            "a.pgn",
            &game_pgn("A", None, None, "1-0", "1. e4 e5 1-0"),
        );
        ingest(
            &mut db,
            &db_path,
            "b.pgn",
            &game_pgn("B", None, None, "1-0", "1. d4 d5 1-0"),
        );
        ingest(
            &mut db,
            &db_path,
            "c.pgn",
            &game_pgn("C", None, None, "1-0", "1. c4 Nf6 1-0"),
        );

        let stats = db.book_position_stats(START_FEN, 2).unwrap();
        assert_eq!(stats.moves.len(), 2);
        assert_eq!(stats.total_games, 3);
        assert_eq!(stats.moves[0].games, 1);
        assert_eq!(stats.moves[1].games, 1);

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn book_start_fast_path_matches_slow_scan() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();
        ingest(
            &mut db,
            &db_path,
            "a.pgn",
            &game_pgn("A", Some(2000), Some(1800), "1-0", "1. e4 e5 1-0"),
        );
        ingest(
            &mut db,
            &db_path,
            "b.pgn",
            &game_pgn("B", Some(1900), Some(2100), "0-1", "1. e4 c5 0-1"),
        );
        ingest(
            &mut db,
            &db_path,
            "c.pgn",
            &game_pgn("C", None, None, "1/2-1/2", "1. d4 d5 1/2-1/2"),
        );
        // Soft-deleted games must not leak into the fast path.
        db.delete_game(CbdbGameId(2)).unwrap();

        assert!(db.book_index_status().unwrap().book_start_ready);
        let fast = db.book_position_stats(START_FEN, 50).unwrap();
        assert_eq!(fast.total_games, 2);
        assert_eq!(move_by(&fast, "e4").games, 2);
        assert_eq!(move_by(&fast, "e4").avg_rating, Some(1950));
        assert_eq!(fast.white_wins, 1);
        assert_eq!(fast.black_wins, 1);

        // Force the slow path by clearing the backfill marker and confirm
        // the replay scan agrees exactly (fresh index: no staleness).
        db.metadata_db.clear_book_start_backfilled().unwrap();
        // New databases are born backfilled, so removing the marker is the
        // only way to exercise the legacy path here.
        assert!(!db.book_index_status().unwrap().book_start_ready);
        let slow = db.book_position_stats(START_FEN, 50).unwrap();
        assert_eq!(slow.total_games, fast.total_games);
        assert_eq!(slow.white_wins, fast.white_wins);
        assert_eq!(slow.draws, fast.draws);
        assert_eq!(slow.black_wins, fast.black_wins);
        assert_eq!(slow.unknown, fast.unknown);
        assert_eq!(slow.avg_rating, fast.avg_rating);
        for m in &fast.moves {
            assert_eq!(move_by(&slow, &m.san).games, m.games);
        }

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn book_start_backfill_repairs_legacy_rows() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();
        ingest(
            &mut db,
            &db_path,
            "a.pgn",
            &game_pgn("A", Some(2000), Some(1800), "1-0", "1. e4 e5 1-0"),
        );
        // Simulate a pre-v5 row: wipe the columns and the marker.
        db.metadata_db
            .update_book_start_batch(&[(0, false, None)])
            .unwrap();
        db.metadata_db.clear_book_start_backfilled().unwrap();
        assert!(!db.book_index_status().unwrap().book_start_ready);

        let done = db.backfill_book_start(None, |_, _| {}).unwrap();
        assert_eq!(done, 1);
        assert!(db.book_index_status().unwrap().book_start_ready);
        let stats = db.book_position_stats(START_FEN, 10).unwrap();
        assert_eq!(stats.total_games, 1);
        assert_eq!(move_by(&stats, "e4").games, 1);

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn book_scan_cancel_aborts_with_cancelled() {
        use std::sync::atomic::AtomicBool;
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();
        ingest(
            &mut db,
            &db_path,
            "a.pgn",
            &game_pgn("A", None, None, "1-0", "1. e4 e5 1-0"),
        );
        let cancel = AtomicBool::new(true);
        let err = db
            .book_position_stats_with_cancel(AFTER_E4_FEN, 10, Some(&cancel))
            .unwrap_err();
        assert!(matches!(err, crate::ChessBrowserError::Cancelled));

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn book_backfill_cancel_keeps_batches_without_marking_ready() {
        use std::sync::atomic::AtomicBool;
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();
        ingest(
            &mut db,
            &db_path,
            "a.pgn",
            &game_pgn("A", None, None, "1-0", "1. e4 e5 1-0"),
        );
        ingest(
            &mut db,
            &db_path,
            "b.pgn",
            &game_pgn("B", None, None, "0-1", "1. d4 d5 0-1"),
        );
        // Simulate pre-v5 rows: wipe the columns and the marker.
        db.metadata_db
            .update_book_start_batch(&[(0, false, None), (1, false, None)])
            .unwrap();
        db.metadata_db.clear_book_start_backfilled().unwrap();

        // Cancel before the first batch boundary aborts without writing the
        // ready marker; committed batches (none here) would survive.
        let cancel = AtomicBool::new(true);
        let err = db
            .backfill_book_start(Some(&cancel), |_, _| {})
            .unwrap_err();
        assert!(matches!(err, crate::ChessBrowserError::Cancelled));
        assert!(!db.book_index_status().unwrap().book_start_ready);

        // A retry without cancel completes and marks ready.
        let done = db.backfill_book_start(None, |_, _| {}).unwrap();
        assert_eq!(done, 2);
        assert!(db.book_index_status().unwrap().book_start_ready);
        let stats = db.book_position_stats(START_FEN, 10).unwrap();
        assert_eq!(stats.total_games, 2);

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn opening_report_over_a_real_reference_database() {
        use crate::game_analysis::{DatabaseReference, opening_report};
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();
        let games = [
            ("A", 2700, 2650, "1. e4 e5 2. Nf3 Nc6 3. Bc4 Bc5 1-0"),
            ("B", 2500, 2400, "1. e4 e5 2. Nf3 d6 1-0"),
            ("C", 2200, 2100, "1. e4 e5 2. Nf3 Nc6 3. Bc4 Nf6 0-1"),
        ];
        for (name, w, b, moves) in games {
            let result = moves.rsplit(' ').next().unwrap();
            ingest(&mut db, &db_path, &format!("{name}.pgn"), &game_pgn(name, Some(w), Some(b), result, moves));
        }
        let analysed: Vec<String> = ["e2e4", "e7e5", "g1f3", "b8c6", "f1b5", "a7a6"]
            .iter()
            .map(|m| m.to_string())
            .collect();

        let mut reference = DatabaseReference::new(&db, None, None).unwrap();
        let report = opening_report(START_FEN, &analysed, &mut reference).unwrap().unwrap();
        assert_eq!(report.last_book_ply, Some(3));
        assert_eq!(report.book_games, Some(2));
        assert_eq!(report.novelty_ply, Some(4));
        assert_eq!(report.known_moves.len(), 1);
        assert_eq!(report.known_moves[0].san, "Bc4");
        assert_eq!(report.known_moves[0].games, 2);
        let cited: Vec<&str> = report.notable_games.iter().map(|g| g.white.as_str()).collect();
        assert_eq!(cited, vec!["W", "W"]);
        assert_eq!(report.notable_games[0].white_elo, Some(2700));
        assert_eq!(report.notable_games[1].white_elo, Some(2200));
        assert_eq!(report.notable_games[0].citation(), "W (2700) – B (2650), A, 1-0");
        // Continuations start at the queried position (after 2...Nc6).
        assert_eq!(report.notable_games[0].continuation, vec!["f1c4", "f8c5"]);
        assert_eq!(report.notable_games[1].continuation, vec!["f1c4", "g8f6"]);
        // A (2700–2650) is both the closest book game and the top-level one.
        let closest = report.closest_game.as_ref().unwrap();
        assert_eq!((closest.game.game_id, closest.shared_positions), (0, 0));
        let top = report.top_level_game.as_ref().unwrap();
        assert_eq!((top.game.game_id, top.ply), (0, 4));
        // Only A has both players at 2500+ (B's Black is 2400).
        assert_eq!(db.rated_game_ids(2500).unwrap(), [0].into_iter().collect());

        // The analysed game itself (id 0 here) is excluded from the counts.
        let mut reference = DatabaseReference::new(&db, Some(0), None).unwrap();
        let report = opening_report(START_FEN, &analysed, &mut reference).unwrap().unwrap();
        assert_eq!(report.book_games, Some(1));
        assert_eq!(report.notable_games.len(), 1);
        assert_eq!(report.notable_games[0].white_elo, Some(2200));

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }
}
