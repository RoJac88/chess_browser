//! Index maintenance: posting construction, full and incremental rebuilds,
//! dirty markers and the rebuild lock.

use super::*;
use super::ingest::PROGRESS_INTERVAL;
use crate::move_code;
use crate::position_index::exact_postings;

const EXACT_REBUILD_FLUSH_POSTINGS: usize = 4_000_000;
/// Upper bound on mask postings buffered before a flush. Mask postings are
/// deduplicated per game (roughly 100-150 distinct piece-square keys per
/// game) and delta-varint encoded (~1-2 bytes each), so this cap yields far
/// fewer, much smaller segments than the old per-ply index produced.
const MASK_REBUILD_FLUSH_POSTINGS: usize = 16_000_000;

/// Minimum game count before an index rebuild fans out across worker
/// threads; below this the single-threaded path avoids pool setup overhead.
const PARALLEL_REBUILD_MIN_GAMES: u64 = 50_000;
/// Cap on concurrent replay workers during index rebuilds.
const REBUILD_MAX_WORKERS: usize = 8;
/// Rebuilds compact inline only up to this many segments: merging dozens
/// right after replay can take longer than the rebuild itself, and lazy
/// rebuilds run on the open path where that delay would block the user.
/// Explicit rebuilds (GUI maintenance tasks, CLI `reindex`/`purge`) follow up
/// with a full `compact_indexes` pass instead, since every exact lookup
/// probes each segment's filter and many segments keep queries slow.
const MAX_SEGMENTS_TO_COMPACT_AFTER_REBUILD: usize = 24;

/// Postings per header-fetch chunk when converting position matches: bounds
/// the transient header map instead of loading headers for every match at
/// once.
#[derive(Clone, Copy, Default)]
pub(crate) struct MaskKeySet {
    bits: [u64; 12], // 12 * 64 = 768 keys: piece(6) << 7 | color(1) << 6 | square(6)
}

impl MaskKeySet {
    pub(crate) fn insert(&mut self, key: u64) {
        self.bits[(key / 64) as usize] |= 1 << (key % 64);
    }

    pub(crate) fn insert_keys(&mut self, keys: &[u64]) {
        for &key in keys {
            self.insert(key);
        }
    }

    /// One posting per set key, ascending.
    pub(crate) fn postings(self, game_id: CbdbGameId) -> Vec<MaskPosting> {
        let mut postings = Vec::new();
        for (word_idx, word) in self.bits.iter().enumerate() {
            let mut word = *word;
            while word != 0 {
                let bit = word.trailing_zeros();
                postings.push(MaskPosting {
                    key: ((word_idx as u64 * 64 + bit as u64) as u16),
                    game_id,
                });
                word &= word - 1;
            }
        }
        postings
    }
}

pub(crate) fn position_postings_from_replayed(
    replay: &pgn::ReplayData,
    moves: &[pgn::GameMove],
    game_id: CbdbGameId,
) -> (Vec<ExactPosting>, Vec<MaskPosting>) {
    // One posting per distinct position the game reaches: repetitions and
    // transpositions collapse into a single (hash, game) posting.
    let mut hashes: Vec<u64> = Vec::with_capacity(replay.positions.len() + 1);
    hashes.push(replay.initial_hash);
    hashes.extend(replay.positions.iter().map(|(hash, _)| *hash));
    let mut exact: Vec<ExactPosting> = Vec::with_capacity(hashes.len());
    exact_postings(
        &hashes,
        |ply| moves.get(ply).map_or(move_code::UNKNOWN, |m| move_code::from_uci(&m.uci)),
        game_id,
        &mut exact,
    );

    // The mask index stores one entry per distinct piece-square key ever seen
    // in the game, not one per (ply, piece): a rook that never moves would
    // otherwise be re-indexed at every ply.
    let mut seen = MaskKeySet::default();
    seen.insert_keys(&replay.initial_piece_keys);
    for (_hash, piece_keys) in &replay.positions {
        seen.insert_keys(piece_keys);
    }
    let mask = seen.postings(game_id);

    (exact, mask)
}

/// Replays one stored game, appending one exact posting per distinct
/// position and the game's deduplicated mask keys, mirroring what live
/// ingestion indexes.
pub(crate) fn push_game_postings(
    game: &GameRecord,
    exact: &mut Vec<ExactPosting>,
    mask: &mut Vec<MaskPosting>,
    rebuild_exact: bool,
    rebuild_mask: bool,
) -> Result<()> {
    let mut board = game.start_board()?;
    let mut seen = MaskKeySet::default();
    let mut hashes: Vec<u64> = Vec::new();
    if rebuild_exact {
        hashes.push(board.hash());
    }
    if rebuild_mask {
        for key in board.piece_keys() {
            seen.insert(key);
        }
    }

    for ply in 0..game.move_count() {
        game.apply(&mut board, ply)?;
        if rebuild_exact {
            hashes.push(board.hash());
        }
        if rebuild_mask {
            for key in board.piece_keys() {
                seen.insert(key);
            }
        }
    }
    if rebuild_exact {
        exact_postings(&hashes, |ply| game.code(ply), game.id, exact);
    }
    if rebuild_mask {
        mask.extend(seen.postings(game.id));
    }
    Ok(())
}

/// Messages flowing from rebuild workers to the coordinator thread.
enum RebuildBatch {
    Exact(Vec<ExactPosting>),
    Mask(Vec<MaskPosting>),
    WorkerDone,
    WorkerFailed(String),
}

/// Tuning and scope knobs shared by the index-rebuild entry points.
#[derive(Clone, Copy)]
struct RebuildOptions {
    exact_flush_postings: usize,
    mask_flush_postings: usize,
    rebuild_exact: bool,
    rebuild_mask: bool,
}

/// Mutable state threaded through a rebuild: progress reporting plus the
/// running segment count.
struct RebuildState<'a> {
    observer: &'a mut Option<RebuildObserver>,
    progress: &'a mut ProgressEmitter,
    segments_flushed: &'a mut u32,
}

/// Worker body for parallel index rebuilds: replays a contiguous id range
/// into local posting buffers and streams sorted batches to the coordinator.
/// Exits quietly when the coordinator drops the channel (fatal error or
/// cancellation elsewhere); failures are reported as [`RebuildBatch::
/// WorkerFailed`].
fn rebuild_worker(
    games: RecordIter,
    opts: RebuildOptions,
    cancel: Arc<AtomicBool>,
    games_done: Arc<AtomicU64>,
    tx: std::sync::mpsc::SyncSender<RebuildBatch>,
) {
    let RebuildOptions {
        exact_flush_postings,
        mask_flush_postings,
        rebuild_exact,
        rebuild_mask,
    } = opts;
    let exact_flush = exact_flush_postings.max(1);
    let mask_flush = mask_flush_postings.max(1);
    let mut exact: Vec<ExactPosting> = Vec::new();
    let mut mask: Vec<MaskPosting> = Vec::new();

    for game in games {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let game = match game {
            Ok(game) => game,
            Err(e) => {
                let _ = tx.send(RebuildBatch::WorkerFailed(format!(
                    "could not read game range: {e}"
                )));
                return;
            }
        };
        if let Err(e) =
            push_game_postings(&game, &mut exact, &mut mask, rebuild_exact, rebuild_mask)
        {
            let _ = tx.send(RebuildBatch::WorkerFailed(format!(
                "could not index game {}: {e}",
                game.id.0
            )));
            return;
        }
        games_done.fetch_add(1, Ordering::Relaxed);

        if rebuild_exact && exact.len() >= exact_flush {
            exact.sort_unstable_by_key(|p| p.hash);
            if tx
                .send(RebuildBatch::Exact(std::mem::take(&mut exact)))
                .is_err()
            {
                return;
            }
        }
        if rebuild_mask
            && mask.len() >= mask_flush
            && tx
                .send(RebuildBatch::Mask(std::mem::take(&mut mask)))
                .is_err()
        {
            return;
        }
    }

    if !cancel.load(Ordering::Relaxed) {
        // Flush remainders so nothing in range is lost; sorting here overlaps
        // with other workers still replaying.
        if rebuild_exact && !exact.is_empty() {
            exact.sort_unstable_by_key(|p| p.hash);
            if tx.send(RebuildBatch::Exact(exact)).is_err() {
                return;
            }
        }
        if rebuild_mask && !mask.is_empty() && tx.send(RebuildBatch::Mask(mask)).is_err() {
            return;
        }
    }
    let _ = tx.send(RebuildBatch::WorkerDone);
}

/// Time-throttled progress dispatcher shared by the sequential and parallel
/// rebuild paths. Mid-stream events carry the best-known segment count; the
/// coordinator emits a final event with exact totals.
struct ProgressEmitter {
    games_total: u64,
    games_done: u64,
    segments_flushed: u32,
    last_emit: Option<std::time::Instant>,
}

impl ProgressEmitter {
    const INTERVAL: std::time::Duration = std::time::Duration::from_millis(200);

    fn new(games_total: u64) -> Self {
        Self {
            games_total,
            games_done: 0,
            segments_flushed: 0,
            last_emit: None,
        }
    }

    fn note_segments(&mut self, segments_flushed: u32) {
        self.segments_flushed = segments_flushed;
    }

    /// Emits progress when at least [`Self::INTERVAL`] elapsed since the last
    /// event. Observer errors abort the rebuild (treated like cancellation).
    fn emit_at(&mut self, observer: &mut Option<RebuildObserver>) -> Result<()> {
        let now = std::time::Instant::now();
        let due = self
            .last_emit
            .is_none_or(|last| now.duration_since(last) >= Self::INTERVAL);
        if !due {
            return Ok(());
        }
        self.last_emit = Some(now);
        if let Some(observer) = observer {
            observer(RebuildProgress {
                games_done: self.games_done,
                games_total: self.games_total,
                segments_flushed: self.segments_flushed,
            })?;
        }
        Ok(())
    }

    /// Sequential path: bumps the internal counter once per replayed game.
    fn advance(&mut self, observer: &mut Option<RebuildObserver>) -> Result<()> {
        self.games_done += 1;
        self.emit_at(observer)
    }

    /// Parallel path: adopts the shared worker counter and throttles events.
    fn sync(&mut self, games_done: u64, observer: &mut Option<RebuildObserver>) -> Result<()> {
        self.games_done = games_done;
        self.emit_at(observer)
    }
}

fn cancelled(cancel: &Option<Arc<AtomicBool>>) -> bool {
    cancel
        .as_ref()
        .is_some_and(|flag| flag.load(Ordering::Relaxed))
}

/// Pure disk-headroom decision so the threshold is unit-testable: requires
/// the current index footprint plus ~15% slack to be available.
pub(crate) fn check_disk_headroom(needed: u64, available: u64) -> std::result::Result<(), String> {
    let required = needed.saturating_add(needed / 7);
    if available >= required {
        Ok(())
    } else {
        Err(format!(
            "Not enough disk space to rebuild the position indexes: about {:.1} GB is required but only {:.1} GB is available",
            required as f64 / 1e9,
            available as f64 / 1e9
        ))
    }
}


impl Database {
    pub fn set_rebuild_observer(&mut self, observer: Option<RebuildObserver>) {
        self.rebuild_observer = observer;
    }

    /// Installs a shared cancel flag consulted between rebuild work units.
    /// Setting the flag aborts an in-flight rebuild with an error while the
    /// dirty marker stays present, so the next board search retries.
    pub fn set_rebuild_cancel(&mut self, cancel: Arc<AtomicBool>) {
        self.rebuild_cancel = Some(cancel);
    }

    pub(crate) fn rebuild_indexes(&mut self) -> Result<()> {
        self.rebuild_indexes_selected(true, true)
    }

    fn rebuild_index(&mut self, kind: IndexKind) -> Result<()> {
        self.rebuild_indexes_selected(kind == IndexKind::Exact, kind == IndexKind::Mask)
    }

    pub(crate) fn rebuild_indexes_selected(&mut self, rebuild_exact: bool, rebuild_mask: bool) -> Result<()> {
        // Estimate rewrite size from the indexes about to be replaced, before
        // they are reset, so a full disk fails fast instead of mid-rebuild.
        self.ensure_rebuild_disk_headroom()?;

        let mut observer = self.rebuild_observer.take();
        let result = self.rebuild_indexes_impl(
            EXACT_REBUILD_FLUSH_POSTINGS,
            MASK_REBUILD_FLUSH_POSTINGS,
            true,
            rebuild_exact,
            rebuild_mask,
            &mut observer,
        );
        self.rebuild_observer = observer;
        result
    }

    pub(crate) fn rebuild_indexes_impl(
        &mut self,
        exact_flush_postings: usize,
        mask_flush_postings: usize,
        compact: bool,
        rebuild_exact: bool,
        rebuild_mask: bool,
        observer: &mut Option<RebuildObserver>,
    ) -> Result<()> {
        if rebuild_exact {
            self.position_index.reset()?;
        }
        if rebuild_mask {
            self.mask_index.reset()?;
        }

        let games_total = self.storage.game_count()? as u64;
        let cancel = self.rebuild_cancel.clone();
        if let Some(observer) = observer {
            observer(RebuildProgress {
                games_done: 0,
                games_total,
                segments_flushed: 0,
            })?;
        }

        let mut progress = ProgressEmitter::new(games_total);
        let mut segments_flushed: u32 = 0;
        let opts = RebuildOptions {
            exact_flush_postings,
            mask_flush_postings,
            rebuild_exact,
            rebuild_mask,
        };
        let mut st = RebuildState {
            observer,
            progress: &mut progress,
            segments_flushed: &mut segments_flushed,
        };

        let outcome = if Self::rebuild_worker_count(games_total) > 1 {
            self.rebuild_indexes_parallel(games_total, &opts, &mut st)
        } else {
            self.rebuild_indexes_sequential(&opts, &mut st)
        };
        outcome?;

        if cancelled(&cancel) {
            return Err(crate::ChessBrowserError::Other(
                "Index rebuild cancelled".into(),
            ));
        }

        // Fold the flushed segments back into one per index so queries pay a
        // single binary search. Memory stays proportional to the segment
        // count, not to the index size. Best-effort: on failure the flushed
        // segments remain valid and queries just walk all of them.
        if compact
            && rebuild_exact
            && self.position_index.segment_count() <= MAX_SEGMENTS_TO_COMPACT_AFTER_REBUILD
        {
            let _ = self.position_index.compact(cancel.as_deref(), None);
        }
        if compact
            && rebuild_mask
            && self.mask_index.segment_count() <= MAX_SEGMENTS_TO_COMPACT_AFTER_REBUILD
        {
            let _ = self.mask_index.compact(cancel.as_deref(), None);
        }

        if let Some(observer) = observer {
            observer(RebuildProgress {
                games_done: games_total,
                games_total,
                segments_flushed,
            })?;
        }
        Ok(())
    }

    fn rebuild_worker_count(games_total: u64) -> usize {
        if games_total < PARALLEL_REBUILD_MIN_GAMES {
            return 1;
        }
        std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1)
            .min(REBUILD_MAX_WORKERS)
    }

    /// Single-threaded fallback for small databases: replays games in order,
    /// flushing postings at the buffer caps.
    fn rebuild_indexes_sequential(
        &mut self,
        opts: &RebuildOptions,
        st: &mut RebuildState<'_>,
    ) -> Result<()> {
        let RebuildOptions {
            exact_flush_postings,
            mask_flush_postings,
            rebuild_exact,
            rebuild_mask,
        } = *opts;
        let cancel = self.rebuild_cancel.clone();
        let observer = &mut *st.observer;
        let progress = &mut *st.progress;
        let segments_flushed = &mut *st.segments_flushed;
        let mut exact_postings: Vec<ExactPosting> = Vec::new();
        let mut mask_postings: Vec<MaskPosting> = Vec::new();

        for game in self.storage.records(CbdbGameId(0), CbdbGameId(u32::MAX))? {
            let g = game?;
            push_game_postings(
                &g,
                &mut exact_postings,
                &mut mask_postings,
                rebuild_exact,
                rebuild_mask,
            )?;
            progress.advance(observer)?;

            if cancelled(&cancel) {
                return Ok(());
            }

            if rebuild_exact && exact_postings.len() >= exact_flush_postings {
                self.position_index
                    .append_exact_segment(&mut exact_postings)?;
                exact_postings.clear();
                *segments_flushed += 1;
                progress.note_segments(*segments_flushed);
            }
            if rebuild_mask && mask_postings.len() >= mask_flush_postings {
                self.mask_index.append_mask_segment(&mut mask_postings)?;
                mask_postings.clear();
                *segments_flushed += 1;
                progress.note_segments(*segments_flushed);
            }
        }

        if rebuild_exact && !exact_postings.is_empty() {
            self.position_index
                .append_exact_segment(&mut exact_postings)?;
            *segments_flushed += 1;
        }
        if rebuild_mask && !mask_postings.is_empty() {
            self.mask_index.append_mask_segment(&mut mask_postings)?;
            *segments_flushed += 1;
        }
        Ok(())
    }

    /// Fans the replay out across scoped worker threads. Each worker owns a
    /// contiguous game-id range and a random-access reader, buffers postings
    /// locally, and sends batches through a bounded channel; only the
    /// coordinator touches the indexes, appending each batch as a segment.
    fn rebuild_indexes_parallel(
        &mut self,
        games_total: u64,
        opts: &RebuildOptions,
        st: &mut RebuildState<'_>,
    ) -> Result<()> {
        let observer = &mut *st.observer;
        let progress = &mut *st.progress;
        let segments_flushed = &mut *st.segments_flushed;
        // Own a copy so worker threads can capture it without borrowing.
        let opts = *opts;
        let workers = Self::rebuild_worker_count(games_total);
        let cancel = self.rebuild_cancel.clone().unwrap_or_default();
        let games_done = Arc::new(AtomicU64::new(0));
        let (tx, rx) = std::sync::mpsc::sync_channel::<RebuildBatch>(2);

        let chunk = games_total.div_ceil(workers as u64);
        let mut handles = Vec::with_capacity(workers);
        for worker in 0..workers {
            let start = worker as u64 * chunk;
            let end = start.saturating_add(chunk).min(games_total);
            if start >= end {
                break;
            }
            let tx = tx.clone();
            let cancel = Arc::clone(&cancel);
            let games_done = Arc::clone(&games_done);
            let games = self
                .storage
                .records(CbdbGameId(start as u32), CbdbGameId(end as u32))?;
            handles.push(
                std::thread::Builder::new()
                    .name(format!("cbdb-index-{worker}"))
                    .spawn(move || {
                        rebuild_worker(
                            games,
                            // Keep the global flush caps per worker. Dividing
                            // them by the worker count creates far too many
                            // segments and turns final compaction into the
                            // bottleneck; these caps still bound total worker
                            // buffers to roughly 1 GiB at eight workers.
                            opts, cancel, games_done, tx,
                        )
                    })?,
            );
        }
        drop(tx);

        let mut failures: Vec<String> = Vec::new();
        let mut fatal: Option<crate::ChessBrowserError> = None;
        let mut done_workers = 0usize;
        while done_workers + failures.len() < handles.len() {
            match rx.recv() {
                Ok(RebuildBatch::Exact(mut postings)) => {
                    if let Err(e) = self.position_index.append_exact_segment(&mut postings) {
                        cancel.store(true, Ordering::Relaxed);
                        fatal = Some(e);
                    } else {
                        *segments_flushed += 1;
                        progress.note_segments(*segments_flushed);
                        if let Err(e) = progress.sync(games_done.load(Ordering::Relaxed), observer)
                        {
                            // Observer failure is treated like cancellation:
                            // stop workers, drain, and surface the error.
                            cancel.store(true, Ordering::Relaxed);
                            fatal = Some(e);
                        }
                    }
                }
                Ok(RebuildBatch::Mask(mut postings)) => {
                    if let Err(e) = self.mask_index.append_mask_segment(&mut postings) {
                        cancel.store(true, Ordering::Relaxed);
                        fatal = Some(e);
                    } else {
                        *segments_flushed += 1;
                        progress.note_segments(*segments_flushed);
                        if let Err(e) = progress.sync(games_done.load(Ordering::Relaxed), observer)
                        {
                            cancel.store(true, Ordering::Relaxed);
                            fatal = Some(e);
                        }
                    }
                }
                Ok(RebuildBatch::WorkerDone) => done_workers += 1,
                Ok(RebuildBatch::WorkerFailed(message)) => {
                    cancel.store(true, Ordering::Relaxed);
                    failures.push(message);
                }
                Err(_) => break,
            }
        }

        for handle in handles {
            if let Err(e) = handle.join() {
                failures.push(if let Some(s) = e.downcast_ref::<&str>() {
                    (*s).to_string()
                } else if let Some(s) = e.downcast_ref::<String>() {
                    s.clone()
                } else {
                    "index rebuild worker panicked".to_string()
                });
            }
        }

        if cancelled(&self.rebuild_cancel) && fatal.is_none() {
            return Err(crate::ChessBrowserError::Other(
                "Index rebuild cancelled".into(),
            ));
        }
        if let Some(e) = fatal {
            return Err(e);
        }
        if let Some(message) = failures.first() {
            return Err(crate::ChessBrowserError::Other(format!(
                "Index rebuild failed: {message}"
            )));
        }
        Ok(())
    }

    /// Fails fast when the disk cannot hold a fresh copy of both indexes.
    /// The current on-disk sizes approximate the rewrite volume; compaction
    /// afterwards can shrink but should not grow them meaningfully.
    fn ensure_rebuild_disk_headroom(&self) -> Result<()> {
        let needed = crate::storage::dir_size(&self.path.join("positions"))
            + crate::storage::dir_size(&self.path.join("mask"));
        if needed == 0 {
            return Ok(());
        }
        let available = fs2::available_space(&self.path)?;
        check_disk_headroom(needed, available).map_err(crate::ChessBrowserError::Other)
    }

    /// Path of the marker that records the position/mask indexes as stale.
    /// Present when at least one game's mainline was edited but the indexes
    /// have not been rebuilt yet. Checked on the filesystem at query time
    /// (never cached in memory) because each command opens its own
    /// `Database`, and a save may happen in another command after this one
    /// was opened.
    pub(crate) fn dirty_marker_path(&self) -> PathBuf {
        Self::generic_dirty_marker_path(&self.path)
    }

    pub(crate) fn generic_dirty_marker_path(db_path: &Path) -> PathBuf {
        db_path.join("indexes.dirty")
    }

    fn index_dirty_marker_path(&self, kind: IndexKind) -> PathBuf {
        Self::specific_dirty_marker_path(&self.path, kind)
    }

    pub(crate) fn specific_dirty_marker_path(db_path: &Path, kind: IndexKind) -> PathBuf {
        db_path.join(match kind {
            IndexKind::Exact => "positions.dirty",
            IndexKind::Mask => "mask.dirty",
        })
    }

    /// True when `kind` must be rebuilt before it can be queried: either its
    /// own marker exists or the legacy combined marker flags both indexes.
    pub(crate) fn index_is_dirty(db_path: &Path, kind: IndexKind) -> bool {
        Self::generic_dirty_marker_path(db_path).exists()
            || Self::specific_dirty_marker_path(db_path, kind).exists()
    }

    pub(crate) fn mark_index_dirty(&self, kind: IndexKind) -> Result<()> {
        Self::write_index_dirty_marker(&self.path, kind)
    }

    /// Atomically drops a dirty marker for one index. Shared with
    /// `migration`, which flags the mask index stale after replacing a v2
    /// database's files with their v3 equivalents.
    pub(crate) fn write_index_dirty_marker(db_path: &Path, kind: IndexKind) -> Result<()> {
        let marker = Self::specific_dirty_marker_path(db_path, kind);
        let tmp = marker.with_extension("dirty.tmp");
        std::fs::write(&tmp, b"")?;
        std::fs::rename(&tmp, &marker)?;
        Ok(())
    }

    /// Flags the position/mask indexes as stale. Cheap (atomic tmp + rename);
    /// the expensive rebuild is deferred until a search actually needs the
    /// indexes.
    pub(crate) fn mark_indexes_dirty(&mut self) -> Result<()> {
        let marker = self.dirty_marker_path();
        let tmp = marker.with_extension("dirty.tmp");
        std::fs::write(&tmp, b"")?;
        std::fs::rename(&tmp, &marker)?;
        Ok(())
    }

    /// Serializes rebuilds across concurrent commands (each command opens its
    /// own `Database`, so several `filter_games` calls can run at once). Held
    /// for the duration of a rebuild; the advisory lock is released when the
    /// returned file is dropped.
    fn lock_for_rebuild(&self) -> Result<File> {
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(self.path.join("indexes.lock"))?;
        lock.lock_exclusive()?;
        Ok(lock)
    }

    /// Rebuilds the position/mask indexes if they are flagged dirty. Called
    /// before every operation that queries them, so a stale index is never
    /// served: after a mainline edit the rebuild is paid here, lazily, instead
    /// of in [`Database::save_game`].
    pub(crate) fn ensure_indexes_current(&mut self, kind: IndexKind) -> Result<()> {
        let generic_marker = self.dirty_marker_path();
        let specific_marker = self.index_dirty_marker_path(kind);
        if !generic_marker.exists() && !specific_marker.exists() {
            // No full-rebuild marker: pending mainline edits are folded in
            // incrementally instead of triggering a from-scratch rebuild.
            if crate::index_maintenance::has_pending(&self.path) {
                self.sync_indexes_incremental()?;
            }
            return Ok(());
        }

        let _lock = self.lock_for_rebuild()?;

        // Another command may have rebuilt (and cleared the marker) while we
        // waited for the lock.
        let generic_dirty = generic_marker.exists();
        if !generic_dirty && !specific_marker.exists() {
            return Ok(());
        }

        self.rebuild_index(kind)?;
        if generic_dirty {
            // Preserve staleness of the other index before clearing the legacy
            // combined marker. Exact searches can therefore avoid rebuilding
            // the much larger mask index, and vice versa. This index's own
            // specific marker (if any) is also cleared: the rebuild just made
            // it current.
            let other = match kind {
                IndexKind::Exact => IndexKind::Mask,
                IndexKind::Mask => IndexKind::Exact,
            };
            self.mark_index_dirty(other)?;
            std::fs::remove_file(generic_marker)?;
            let _ = std::fs::remove_file(specific_marker);
        } else {
            std::fs::remove_file(specific_marker)?;
            // A targeted full rebuild supersedes any queued deltas.
            crate::index_maintenance::clear_all(&self.path);
        }
        Ok(())
    }

    /// Replays only the games queued in `index_dirty_ids`, appending their
    /// fresh postings as delta segments for both indexes in a single pass,
    /// then clears the queue. Falls back to a full rebuild when the queue
    /// outgrows [`crate::index_maintenance::exceeds_threshold`].
    ///
    /// Serialized by the same advisory lock as full rebuilds so concurrent
    /// readers never duplicate work.
    pub(crate) fn sync_indexes_incremental(&mut self) -> Result<()> {
        use crate::index_maintenance as im;

        let mut pending = im::read_list(&self.path, im::DIRTY_IDS_FILE)?;
        if pending.is_empty() {
            im::remove_list(&self.path, im::DIRTY_IDS_FILE);
            return Ok(());
        }

        let games_total = self.storage.game_count()? as u64;
        if im::exceeds_threshold(pending.len(), games_total) {
            self.mark_indexes_dirty()?;
            im::remove_list(&self.path, im::DIRTY_IDS_FILE);
            return Ok(());
        }

        let _lock = self.lock_for_rebuild()?;

        // Another reader may have synced while we waited on the lock.
        pending = im::read_list(&self.path, im::DIRTY_IDS_FILE)?;
        if pending.is_empty() {
            im::remove_list(&self.path, im::DIRTY_IDS_FILE);
            return Ok(());
        }

        let mut observer = self.rebuild_observer.take();
        let result = self.sync_indexes_incremental_impl(&pending, &mut observer);
        self.rebuild_observer = observer;
        result?;

        // Fresh postings are live; drop the queue. Tombstones stay until a
        // compaction physically removes the stale postings they shadow.
        im::remove_list(&self.path, im::DIRTY_IDS_FILE);
        Ok(())
    }

    fn sync_indexes_incremental_impl(
        &mut self,
        ids: &[u32],
        observer: &mut Option<RebuildObserver>,
    ) -> Result<()> {
        const EXACT_FLUSH: usize = 4_000_000;
        const MASK_FLUSH: usize = 16_000_000;

        let games_total = self.storage.game_count()? as u64;
        if let Some(observer) = observer {
            observer(RebuildProgress {
                games_done: 0,
                games_total,
                segments_flushed: 0,
            })?;
        }

        let cancel = self.rebuild_cancel.clone();
        let mut exact_postings: Vec<ExactPosting> = Vec::new();
        let mut mask_postings: Vec<MaskPosting> = Vec::new();
        let mut segments_flushed: u32 = 0;
        let mut done = 0u64;
        let mut games = self.storage.reader()?;

        for &id in ids {
            if cancelled(&cancel) {
                return Err(crate::ChessBrowserError::Other(
                    "Index update cancelled".into(),
                ));
            }
            let game = games.read_record(CbdbGameId(id))?.ok_or_else(|| {
                crate::ChessBrowserError::DatabaseCorrupt(format!(
                    "queued game {id} is missing from games.dat"
                ))
            })?;
            push_game_postings(&game, &mut exact_postings, &mut mask_postings, true, true)?;
            done += 1;

            if exact_postings.len() >= EXACT_FLUSH {
                self.position_index
                    .append_exact_segment(&mut exact_postings)?;
                exact_postings.clear();
                segments_flushed += 1;
            }
            if mask_postings.len() >= MASK_FLUSH {
                self.mask_index.append_mask_segment(&mut mask_postings)?;
                mask_postings.clear();
                segments_flushed += 1;
            }

            if (done.is_multiple_of(PROGRESS_INTERVAL as u64) || done == ids.len() as u64)
                && let Some(observer) = observer
            {
                observer(RebuildProgress {
                    games_done: done,
                    games_total,
                    segments_flushed,
                })?;
            }
        }

        let mut promotions: Vec<(u32, u32)> = Vec::new();
        if !exact_postings.is_empty() {
            let seg = self
                .position_index
                .append_exact_segment(&mut exact_postings)?;
            for &id in ids {
                promotions.push((id, seg));
            }
        }
        if !mask_postings.is_empty() {
            let seg = self.mask_index.append_mask_segment(&mut mask_postings)?;
            // The mask segment covers every queued game as well.
            for &id in ids {
                promotions.push((id, seg));
            }
        }

        // Tombstoned games become authoritative starting at their delta
        // segments; older segments keep being filtered.
        crate::index_maintenance::promote_tombstones(&self.path, &promotions)?;
        Ok(())
    }

    pub fn dirty_indexes(&self) -> Vec<DbIndex> {
        let mut dirty = Vec::with_capacity(2);
        for (index, kind) in [
            (DbIndex::Positions, IndexKind::Exact),
            (DbIndex::Mask, IndexKind::Mask),
        ] {
            if Self::index_is_dirty(&self.path, kind) {
                dirty.push(index);
            }
        }
        dirty
    }

    /// Rebuilds every stale board-search index in one replay pass over
    /// `games.dat`, returning the indexes that were rebuilt. Returns an empty
    /// vector when nothing is stale.
    ///
    /// A single pass matters when both indexes are stale: each worker replays
    /// its games once and emits both posting kinds, instead of the lazy path's
    /// two full replays through [`Self::ensure_indexes_current`].
    pub fn reindex_dirty(&mut self) -> Result<Vec<DbIndex>> {
        self.ensure_writable()?;
        let targets = self.dirty_indexes();
        if targets.is_empty() {
            return Ok(targets);
        }
        let rebuild_exact = targets.contains(&DbIndex::Positions);
        let rebuild_mask = targets.contains(&DbIndex::Mask);

        self.rebuild_indexes_selected(rebuild_exact, rebuild_mask)?;

        // The rebuilt indexes are current; drop every marker that flagged
        // them. The generic marker implies both were stale, so removing it is
        // safe exactly when both were rebuilt.
        let _ = std::fs::remove_file(self.dirty_marker_path());
        if rebuild_exact {
            let _ = std::fs::remove_file(Self::specific_dirty_marker_path(
                &self.path,
                IndexKind::Exact,
            ));
        }
        if rebuild_mask {
            let _ = std::fs::remove_file(Self::specific_dirty_marker_path(
                &self.path,
                IndexKind::Mask,
            ));
        }
        Ok(targets)
    }

    /// Rebuilds one board-search index even when no marker flags it stale.
    /// Routes through the lazy machinery so marker bookkeeping (including the
    /// legacy combined marker) and post-rebuild compaction stay identical to
    /// an ordinary staleness repair.
    pub fn reindex_forced(&mut self, index: DbIndex) -> Result<()> {
        self.ensure_writable()?;
        let kind = index.to_kind();
        self.mark_index_dirty(kind)?;
        self.ensure_indexes_current(kind)
    }

    /// Rebuilds both board-search indexes in a single replay pass, even when
    /// no marker flags them stale — the opening-explorer "build indexes"
    /// action for databases whose indexes were never built. Both markers are
    /// written first so a cancelled or failed rebuild leaves the indexes
    /// flagged stale (and thus retried by the next query), matching the
    /// targeted [`Self::reindex_forced`] flow.
    pub fn reindex_forced_all(&mut self) -> Result<Vec<DbIndex>> {
        self.ensure_writable()?;
        Self::write_index_dirty_marker(&self.path, IndexKind::Exact)?;
        Self::write_index_dirty_marker(&self.path, IndexKind::Mask)?;
        self.rebuild_indexes_selected(true, true)?;
        let _ = std::fs::remove_file(self.dirty_marker_path());
        let _ = std::fs::remove_file(Self::specific_dirty_marker_path(
            &self.path,
            IndexKind::Exact,
        ));
        let _ = std::fs::remove_file(Self::specific_dirty_marker_path(
            &self.path,
            IndexKind::Mask,
        ));
        // Both indexes are authoritative again: queued deltas are meaningless
        // and tombstones (which point at pre-rebuild segment ids) would hide
        // fresh postings, so drop both lists.
        crate::index_maintenance::clear_all(&self.path);
        Ok(vec![DbIndex::Positions, DbIndex::Mask])
    }
}

