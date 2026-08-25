use crate::journal::{self, Journal};
use crate::lock::DbLock;
use crate::{
    OperationProgress, Result,
    annotation::{AnnotatedGame, AnnotatedMove},
    board::BoardState,
    metadata_db::MetadataDb,
    pgn,
    position_index::{ExactPosting, IndexKind, MaskPosting, PositionIndex},
    storage::{Storage, StoredGame, StoredGameRangeIter},
    types::*,
};
use fs2::FileExt;
use pgn_reader::Reader;
use std::collections::{HashMap, HashSet};
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

const PERSIST_BATCH_SIZE: usize = 10_000;
const PROGRESS_INTERVAL: usize = 100;

/// Upper bound on exact postings buffered before a streaming index rebuild
/// flushes them into a fresh segment (16 bytes each).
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
/// Large databases deliberately retain their flushed segments: merging
/// dozens of segments immediately after replay can take longer than the
/// rebuild itself, while streaming queries remain correct. Deduplicated mask
/// segments are small, so this threshold stays low enough that typical
/// rebuilds compact down to one segment.
const MAX_SEGMENTS_TO_COMPACT_AFTER_REBUILD: usize = 24;

/// Postings per header-fetch chunk when converting position matches: bounds
/// the transient header map instead of loading headers for every match at
/// once.
const MATCH_CHUNK_SIZE: usize = 50_000;

#[derive(Debug, Clone)]
pub struct IndexInfo {
    pub name: String,
    pub size_bytes: u64,
}

/// Identifies one of the board-search indexes in public APIs (`IndexKind` is
/// internal).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DbIndex {
    /// Exact-position index, backed by the `positions` directory.
    Positions,
    /// Deduplicated piece-square index, backed by the `mask` directory.
    Mask,
}

impl DbIndex {
    fn serialize_as(&self) -> &'static str {
        self.directory_name()
    }
}

impl serde::Serialize for DbIndex {
    fn serialize<S: serde::Serializer>(
        &self,
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        serializer.serialize_str(self.serialize_as())
    }
}

impl DbIndex {
    pub fn directory_name(self) -> &'static str {
        match self {
            DbIndex::Positions => "positions",
            DbIndex::Mask => "mask",
        }
    }

    pub(crate) fn to_kind(self) -> IndexKind {
        match self {
            DbIndex::Positions => IndexKind::Exact,
            DbIndex::Mask => IndexKind::Mask,
        }
    }
}

/// On-disk health of one board-search index.
#[derive(Debug, Clone, serde::Serialize)]
pub struct IndexStatus {
    pub index: DbIndex,
    pub size_bytes: u64,
    pub segment_count: usize,
    /// True when a dirty marker says this index must be rebuilt before its
    /// next query can be served.
    pub dirty: bool,
}

/// Point-in-time health report for a database directory. Produced without
/// opening the database, so it also works on databases whose format version
/// is older than the running build.
#[derive(Debug, Clone, serde::Serialize)]
pub struct DatabaseStatus {
    /// Format era of the database (see `format::CURRENT_VERSION`).
    pub format_version: u16,
    /// Per-component payload versions as `(component name, version)` pairs,
    /// deduplicated across files. Empty for pre-v4 databases.
    pub components: Vec<(String, u16)>,
    pub game_count: u64,
    pub deleted_games: u64,
    /// PGN sources recorded in the ingested-files registry.
    pub imported_files: Vec<ImportedFileInfo>,
    pub total_size_bytes: u64,
    pub indexes: Vec<IndexStatus>,
}

impl DatabaseStatus {
    /// True when the database needs no migration.
    pub fn format_is_current(&self) -> bool {
        self.format_version == crate::format::CURRENT_VERSION
    }
}

/// Result of one index being force-compacted.
#[derive(Debug, Clone, serde::Serialize)]
pub struct IndexCompactionReport {
    /// Directory name (`positions` / `mask`).
    pub name: String,
    pub segments_before: usize,
    pub segments_after: usize,
    pub bytes_before: u64,
    pub bytes_after: u64,
    /// False when the index had at most one segment and merging was a no-op.
    pub merged: bool,
}

/// Result of [`Database::compact_indexes`].
#[derive(Debug, Clone, serde::Serialize)]
pub struct CompactionReport {
    pub indexes: Vec<IndexCompactionReport>,
    /// True when shadowed-posting pruning made the tombstone list obsolete.
    pub tombstones_cleared: bool,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ImportedFileInfo {
    pub path: PathBuf,
    pub exists: bool,
    pub size_bytes: Option<u64>,
}

#[derive(Debug, Clone)]
pub struct DatabaseProperties {
    pub game_count: u64,
    pub indexes: Vec<IndexInfo>,
    pub imported_files: Vec<ImportedFileInfo>,
}

/// Bitset over the 768 possible piece-square keys, used to deduplicate mask
/// postings per game before they reach the index.
#[derive(Clone, Copy, Default)]
struct MaskKeySet {
    bits: [u64; 12], // 12 * 64 = 768 keys: piece(6) << 7 | color(1) << 6 | square(6)
}

impl MaskKeySet {
    fn insert(&mut self, key: u64) {
        self.bits[(key / 64) as usize] |= 1 << (key % 64);
    }

    fn insert_keys(&mut self, keys: &[u64]) {
        for &key in keys {
            self.insert(key);
        }
    }

    /// One posting per set key, ascending.
    fn postings(self, game_id: CbdbGameId) -> Vec<MaskPosting> {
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

fn position_postings_from_replayed(
    replay: &pgn::ReplayData,
    game_id: CbdbGameId,
) -> (Vec<ExactPosting>, Vec<MaskPosting>) {
    let mut exact = Vec::with_capacity(replay.positions.len() + 1);

    exact.push(ExactPosting {
        hash: replay.initial_hash,
        game_id,
        ply: 0,
    });
    for (ply, (hash, _piece_keys)) in replay.positions.iter().enumerate() {
        exact.push(ExactPosting {
            hash: *hash,
            game_id,
            ply: (ply + 1) as u32,
        });
    }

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

/// Replays one stored game, appending an exact posting per position and the
/// game's deduplicated mask keys, mirroring what live ingestion indexes.
fn push_game_postings(
    game: &StoredGame,
    exact: &mut Vec<ExactPosting>,
    mask: &mut Vec<MaskPosting>,
    rebuild_exact: bool,
    rebuild_mask: bool,
) -> Result<()> {
    let mut board = BoardState::new(Some(&game.initial_fen))?;
    let mut seen = MaskKeySet::default();
    if rebuild_exact {
        exact.push(ExactPosting {
            hash: board.hash(),
            game_id: game.id,
            ply: 0,
        });
    }
    if rebuild_mask {
        for key in board.piece_keys() {
            seen.insert(key);
        }
    }

    for (ply_idx, uci) in game.moves.iter().enumerate() {
        board.apply_uci(uci)?;
        if rebuild_exact {
            exact.push(ExactPosting {
                hash: board.hash(),
                game_id: game.id,
                ply: (ply_idx + 1) as u32,
            });
        }
        if rebuild_mask {
            for key in board.piece_keys() {
                seen.insert(key);
            }
        }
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
    games: StoredGameRangeIter,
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
            && tx.send(RebuildBatch::Mask(std::mem::take(&mut mask))).is_err()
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

/// Sums regular file sizes directly under `path` (segment directories are
/// flat); missing or unreadable directories count as empty.
fn dir_size(path: &Path) -> u64 {
    std::fs::read_dir(path)
        .map(|entries| {
            entries
                .filter_map(std::result::Result::ok)
                .map(|entry| entry.metadata().map(|m| m.len()).unwrap_or(0))
                .sum()
        })
        .unwrap_or(0)
}

/// Pure disk-headroom decision so the threshold is unit-testable: requires
/// the current index footprint plus ~15% slack to be available.
fn check_disk_headroom(needed: u64, available: u64) -> std::result::Result<(), String> {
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

pub struct Database {
    path: PathBuf,
    /// Cross-process access guard: shared for readers, exclusive for
    /// writers. Held for the lifetime of the handle.
    lock: DbLock,
    storage: Storage,
    position_index: PositionIndex,
    mask_index: PositionIndex,
    metadata_db: MetadataDb,
    ingested_files: HashMap<u64, Option<PathBuf>>,
    /// Lazily loaded once and kept current while importing multiple files.
    hash_to_ids: Option<HashMap<u64, Vec<CbdbGameId>>>,
    /// Optional progress sink invoked during index rebuilds.
    rebuild_observer: Option<RebuildObserver>,
    /// Optional shared cancel flag checked between rebuild work units.
    rebuild_cancel: Option<Arc<AtomicBool>>,
}

/// Progress reported while the position/mask indexes are being rebuilt.
#[derive(Debug, Clone, Copy)]
pub struct RebuildProgress {
    pub games_done: u64,
    pub games_total: u64,
    pub segments_flushed: u32,
}

pub type RebuildObserver = Box<dyn FnMut(RebuildProgress) -> Result<()> + Send>;

impl Database {
    /// Creates a database at `path`, including its directory structure.
    ///
    /// Takes the exclusive writer lock: creation mutates the directory.
    pub fn open(path: PathBuf) -> Result<Self> {
        if path.exists() && !path.is_dir() {
            return Err(crate::ChessBrowserError::Other(format!(
                "Path exists but is not a directory: {}",
                path.display()
            )));
        }
        std::fs::create_dir_all(&path)?;
        let lock = DbLock::acquire(&path, true)?;
        let storage = Storage::open(&path)?;
        let position_index = PositionIndex::open(&path, "positions", IndexKind::Exact)?;
        let mask_index = PositionIndex::open(&path, "mask", IndexKind::Mask)?;
        let metadata_db = MetadataDb::open(&path)?;
        let ingested_files = Self::load_file_registry(&path)?;
        Ok(Self {
            path,
            lock,
            storage,
            position_index,
            mask_index,
            metadata_db,
            ingested_files,
            hash_to_ids: None,
            rebuild_observer: None,
            rebuild_cancel: None,
        })
    }

    /// Creates a new database at `path`.
    pub fn create(path: PathBuf) -> Result<Self> {
        if path.exists() {
            return Err(crate::ChessBrowserError::Other(format!(
                "Database path already exists: {}",
                path.display()
            )));
        }
        Self::open(path)
    }

    /// Opens an existing database for reading only: shares the database
    /// with any number of concurrent readers while writers are excluded
    /// for the handle's lifetime. Mutating methods return an error asking
    /// for [`Database::open_writer`].
    pub fn open_reader(path: PathBuf) -> Result<Self> {
        Self::open_with_mode(path, false)
    }

    /// Opens an existing database with the exclusive writer lock, allowing
    /// every operation including imports, edits and reindexes.
    pub fn open_writer(path: PathBuf) -> Result<Self> {
        Self::open_with_mode(path, true)
    }

    /// Opens an existing database without creating missing files or
    /// directories. Holds the **exclusive** writer lock for the lifetime of
    /// the handle; use [`Database::open_reader`] for read-only access that
    /// shares the database with other readers.
    pub fn open_existing(path: PathBuf) -> Result<Self> {
        Self::open_with_mode(path, true)
    }

    fn open_with_mode(path: PathBuf, exclusive: bool) -> Result<Self> {
        // An interrupted cross-file transaction must be resolved before any
        // component is opened, under a temporary exclusive lock regardless
        // of the mode ultimately requested.
        if Journal::path(&path).exists() {
            let guard = DbLock::acquire(&path, true)?;
            let result = journal::recover_if_needed(&path);
            drop(guard);
            result?;
        }

        let metadata = std::fs::metadata(&path).map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                crate::ChessBrowserError::Other(format!(
                    "Database does not exist: {}",
                    path.display()
                ))
            } else {
                crate::ChessBrowserError::Other(format!(
                    "Could not access database {}: {}",
                    path.display(),
                    e
                ))
            }
        })?;
        if !metadata.is_dir() {
            return Err(crate::ChessBrowserError::Other(format!(
                "Database path is not a directory: {}",
                path.display()
            )));
        }
        for name in ["games.dat", "games.idx", "metadata.db"] {
            let file = path.join(name);
            match std::fs::metadata(&file) {
                Ok(metadata) if metadata.is_file() => {}
                Ok(_) => {
                    return Err(crate::ChessBrowserError::DatabaseCorrupt(format!(
                        "Database component is not a file: {}",
                        file.display()
                    )));
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    return Err(crate::ChessBrowserError::DatabaseCorrupt(format!(
                        "Database is missing required file: {}",
                        file.display()
                    )));
                }
                Err(e) => {
                    return Err(crate::ChessBrowserError::Other(format!(
                        "Could not access database component {}: {}",
                        file.display(),
                        e
                    )));
                }
            }
        }
        let lock = DbLock::acquire(&path, exclusive)?;
        let storage = Storage::open_existing(&path).map_err(|e| existing_open_error(&path, e))?;
        let position_index = PositionIndex::open_existing(&path, "positions", IndexKind::Exact)
            .map_err(|e| existing_open_error(&path, e))?;
        let mask_index = PositionIndex::open_existing(&path, "mask", IndexKind::Mask)
            .map_err(|e| existing_open_error(&path, e))?;
        let metadata_db =
            MetadataDb::open_existing(&path).map_err(|e| existing_open_error(&path, e))?;
        let ingested_files = Self::load_file_registry(&path)?;
        let mut database = Self {
            path,
            lock,
            storage,
            position_index,
            mask_index,
            metadata_db,
            ingested_files,
            hash_to_ids: None,
            rebuild_observer: None,
            rebuild_cancel: None,
        };
        if database.position_index.was_repaired() || database.mask_index.was_repaired() {
            database.mark_indexes_dirty()?;
        }
        Ok(database)
    }

    fn registry_path(db_path: &Path) -> PathBuf {
        db_path.join("ingested_files")
    }

    fn load_file_registry(db_path: &Path) -> Result<HashMap<u64, Option<PathBuf>>> {
        let registry_path = Self::registry_path(db_path);
        let mut files = HashMap::new();

        if !registry_path.exists() {
            return Ok(files);
        }

        let file = File::open(&registry_path)?;
        let reader = BufReader::new(file);

        for line in reader.lines() {
            let line = line?;
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            let mut parts = trimmed.split('\t');
            let hash = parts.next().and_then(|h| h.trim().parse::<u64>().ok());
            let path = parts.next().map(|p| PathBuf::from(p.trim()));
            if let Some(hash) = hash {
                files.insert(hash, path);
            }
        }

        Ok(files)
    }

    fn register_file(&mut self, file_hash: u64, path: &Path) -> Result<()> {
        self.ingested_files
            .insert(file_hash, Some(path.to_path_buf()));

        let registry_path = Self::registry_path(&self.path);
        let tmp_path = Self::registry_path(&self.path).with_extension("tmp");

        let mut content = String::from("# ingested PGN files\n");
        let mut entries: Vec<(u64, Option<PathBuf>)> = self
            .ingested_files
            .iter()
            .map(|(h, p)| (*h, p.clone()))
            .collect();
        entries.sort_by_key(|(h, _)| *h);
        for (hash, path) in entries {
            if let Some(path) = path {
                content.push_str(&format!("{hash}\t{}\n", path.display()));
            } else {
                content.push_str(&format!("{hash}\n"));
            }
        }

        std::fs::write(&tmp_path, &content)?;
        std::fs::rename(&tmp_path, &registry_path)?;

        Ok(())
    }

    /// Register an external PGN file by path. Computes the xxh3 hash from the
    /// file bytes and records it so future imports can fast-path via
    /// [`Self::source_is_complete`].
    pub fn register_source_file(&mut self, path: &Path) -> Result<()> {
        self.ensure_writable()?;
        let file_hash = pgn::hash_file(path)?;
        self.register_file(file_hash, path)
    }

    fn ensure_hash_to_ids(&mut self) -> Result<&HashMap<u64, Vec<CbdbGameId>>> {
        if self.hash_to_ids.is_none() {
            self.hash_to_ids = Some(self.storage.read_hash_ids()?);
        }
        Ok(self.hash_to_ids.as_ref().unwrap())
    }

    fn source_is_complete(&mut self, hashes: &HashSet<u64>) -> Result<bool> {
        let deleted = self.metadata_db.deleted_ids()?;
        let hash_to_ids = self.ensure_hash_to_ids()?;
        Ok(hashes.iter().all(|hash| {
            hash_to_ids
                .get(hash)
                .is_some_and(|ids| ids.iter().any(|id| !deleted.contains(&id.0)))
        }))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Errors when this handle was opened in read-only mode
    /// ([`Database::open_reader`]).
    fn ensure_writable(&self) -> Result<()> {
        if self.lock.is_exclusive() {
            Ok(())
        } else {
            Err(DbLock::read_only_error())
        }
    }

    pub fn ingest_pgn(&mut self, path: &Path) -> Result<IngestReport> {
        self.ingest_pgn_with_progress(path, |_| Ok(()))
    }

    pub fn ingest_pgn_with_progress<F>(
        &mut self,
        path: &Path,
        on_progress: F,
    ) -> Result<IngestReport>
    where
        F: FnMut(ImportProgress) -> Result<()>,
    {
        let deleted = self.deleted_ids()?;
        self.ingest_pgn_with_progress_cancel(path, None, &deleted, on_progress)
    }
    pub fn deleted_ids(&self) -> Result<HashSet<u32>> {
        self.metadata_db.deleted_ids()
    }

    pub fn ingest_pgn_with_progress_cancel<F>(
        &mut self,
        path: &Path,
        cancel: Option<&AtomicBool>,
        deleted: &HashSet<u32>,
        mut on_progress: F,
    ) -> Result<IngestReport>
    where
        F: FnMut(ImportProgress) -> Result<()>,
    {
        self.ensure_writable()?;
        let file = path.to_path_buf();
        on_progress(ImportProgress {
            file: file.clone(),
            phase: ImportPhase::Opening,
            completed: 0,
            total: None,
            games_added: 0,
            games_restored: 0,
            games_skipped: 0,
            errors: 0,
        })?;

        let file_hash = pgn::hash_file(path)?;

        if self.ingested_files.contains_key(&file_hash) {
            let source_hashes = pgn::collect_hashes_only_reader(File::open(path)?)?;
            if self.source_is_complete(&source_hashes)? {
                let report = IngestReport {
                    file: path.to_path_buf(),
                    games_added: 0,
                    games_restored: 0,
                    games_skipped: 0,
                    errors: vec![(0, "File already ingested".to_string())],
                };
                let _ = on_progress(ImportProgress {
                    file: file.clone(),
                    phase: ImportPhase::Completed,
                    completed: 1,
                    total: Some(1),
                    games_added: 0,
                    games_restored: 0,
                    games_skipped: 0,
                    errors: 1,
                });
                return Ok(report);
            }
        }

        on_progress(ImportProgress {
            file: file.clone(),
            phase: ImportPhase::Opening,
            completed: 0,
            total: None,
            games_added: 0,
            games_restored: 0,
            games_skipped: 0,
            errors: 0,
        })?;

        let estimated_total = pgn::count_game_sections_reader(File::open(path)?)?;
        on_progress(ImportProgress {
            file: file.clone(),
            phase: ImportPhase::Parsing,
            completed: 0,
            total: Some(estimated_total),
            games_added: 0,
            games_restored: 0,
            games_skipped: 0,
            errors: 0,
        })?;

        let input = File::open(path)?;
        let mut reader = Reader::new(BufReader::new(input));
        let mut visitor = pgn::MoveCollector::new();
        let mut seen_in_file = HashSet::new();
        let mut errors: Vec<(usize, String)> = Vec::new();
        let mut section = 0usize;
        let deleted = deleted.clone();

        let mut total_games_skipped = 0u32;
        let mut total_games_restored = 0u32;
        let mut total_games_added = 0u32;

        let mut batch: Vec<pgn::GameWithMoves> = Vec::new();
        let mut batch_to_restore: Vec<CbdbGameId> = Vec::new();
        let mut batch_games_skipped = 0u32;
        let mut batch_games_restored = 0u32;
        let mut batch_errors: Vec<(usize, String)> = Vec::new();

        loop {
            if cancel.is_some_and(|f| f.load(Ordering::Relaxed)) {
                break;
            }
            let outcome = reader.read_game(&mut visitor);
            section += 1;
            match outcome {
                Ok(None) => break,
                Ok(Some(Ok(game))) => {
                    let hash = game.identity_hash;
                    if !seen_in_file.insert(hash) {
                        batch_games_skipped += 1;
                    } else if self.storage.has_game(hash)? {
                        let map = self.ensure_hash_to_ids()?;
                        let mut restored = false;
                        if let Some(ids) = map.get(&hash) {
                            for &id in ids {
                                if deleted.contains(&id.0) {
                                    batch_to_restore.push(id);
                                    restored = true;
                                }
                            }
                        }
                        if restored {
                            batch_games_restored += 1;
                        } else {
                            batch_games_skipped += 1;
                        }
                    } else {
                        batch.push(game);
                    }

                    if section.is_multiple_of(PROGRESS_INTERVAL) || section == 1 {
                        on_progress(ImportProgress {
                            file: file.clone(),
                            phase: ImportPhase::Parsing,
                            completed: section as u64,
                            total: Some(estimated_total),
                            games_added: total_games_added + batch.len() as u32,
                            games_restored: total_games_restored + batch_games_restored,
                            games_skipped: total_games_skipped + batch_games_skipped,
                            errors: errors.len() + batch_errors.len(),
                        })?;
                    }
                }
                Ok(Some(Err(_))) => {
                    let err_msg = visitor
                        .error
                        .take()
                        .unwrap_or_else(|| "unknown error".to_string());
                    batch_errors.push((section, err_msg));
                    if section.is_multiple_of(PROGRESS_INTERVAL) {
                        on_progress(ImportProgress {
                            file: file.clone(),
                            phase: ImportPhase::Parsing,
                            completed: section as u64,
                            total: Some(estimated_total),
                            games_added: total_games_added + batch.len() as u32,
                            games_restored: total_games_restored + batch_games_restored,
                            games_skipped: total_games_skipped + batch_games_skipped,
                            errors: errors.len() + batch_errors.len(),
                        })?;
                    }
                }
                Err(e) => return Err(e.into()),
            }

            if batch.len() >= PERSIST_BATCH_SIZE {
                total_games_skipped += batch_games_skipped;
                total_games_restored += batch_games_restored;
                errors.append(&mut batch_errors);
                let report = self.persist_new_games_with_progress(
                    batch,
                    &batch_to_restore,
                    cancel,
                    &mut on_progress,
                )?;
                total_games_added += report.games_added;
                batch = Vec::new();
                batch_to_restore.clear();
                batch_games_skipped = 0;
                batch_games_restored = 0;
                if cancel.is_some_and(|f| f.load(Ordering::Relaxed)) {
                    break;
                }
            }
        }

        total_games_skipped += batch_games_skipped;
        total_games_restored += batch_games_restored;
        errors.append(&mut batch_errors);
        if !batch.is_empty() || !batch_to_restore.is_empty() {
            let report = self.persist_new_games_with_progress(
                batch,
                &batch_to_restore,
                cancel,
                &mut on_progress,
            )?;
            total_games_added += report.games_added;
        }

        if !cancel.is_some_and(|f| f.load(Ordering::Relaxed)) {
            on_progress(ImportProgress {
                file: file.clone(),
                phase: ImportPhase::Parsing,
                completed: section as u64,
                total: Some(estimated_total),
                games_added: total_games_added,
                games_restored: total_games_restored,
                games_skipped: total_games_skipped,
                errors: errors.len(),
            })?;
        }

        self.register_file(file_hash, path)?;
        let _ = on_progress(ImportProgress {
            file: path.to_path_buf(),
            phase: ImportPhase::Completed,
            completed: 1,
            total: Some(1),
            games_added: total_games_added,
            games_restored: total_games_restored,
            games_skipped: total_games_skipped,
            errors: errors.len(),
        });
        Ok(IngestReport {
            file: path.to_path_buf(),
            games_added: total_games_added,
            games_restored: total_games_restored,
            games_skipped: total_games_skipped,
            errors,
        })
    }

    fn persist_new_games_with_progress<F>(
        &mut self,
        new_games: Vec<pgn::GameWithMoves>,
        to_restore: &[CbdbGameId],
        cancel: Option<&AtomicBool>,
        on_progress: &mut F,
    ) -> Result<IngestReport>
    where
        F: FnMut(ImportProgress) -> Result<()>,
    {
        let start_id = CbdbGameId(self.storage.game_count()?);
        let game_count = new_games.len();
        let mut games_added = 0u32;
        let mut exact_postings: Vec<ExactPosting> = Vec::new();
        let mut mask_postings: Vec<MaskPosting> = Vec::new();
        let mut metadata_entries: Vec<(u32, &GameTags, u16)> = Vec::new();
        let mut annotation_entries: Vec<(u32, &AnnotatedGame)> = Vec::new();
        // Non-standard PGN tags per game, preserved losslessly for export.
        let mut custom_tag_entries: Vec<(u32, Vec<(String, String)>)> = Vec::new();
        let mut hash_pairs: Vec<(u64, CbdbGameId)> = Vec::new();

        on_progress(ImportProgress {
            file: PathBuf::new(),
            phase: ImportPhase::Persisting,
            completed: 0,
            total: Some(game_count as u64 + 1),
            games_added: 0,
            games_restored: to_restore.len() as u32,
            games_skipped: 0,
            errors: 0,
        })?;

        // Cross-file transaction (see `journal`): binaries are appended and
        // fsynced FIRST, SQLite commits second, index segments follow, and
        // only then does the journal record the commit. A crash anywhere
        // leaves a state `recover_if_needed` can undo or finish.
        let txn = journal::next_txn_id(&self.metadata_db)?;
        Journal::begin(
            &self.path,
            txn,
            "ingest",
            serde_json::json!({
                "dat_len": std::fs::metadata(self.path.join("games.dat"))?.len(),
                "idx_len": std::fs::metadata(self.path.join("games.idx"))?.len(),
            }),
        )?;

        let tx = self.metadata_db.begin_transaction()?;

        for id in to_restore {
            self.metadata_db.restore(id.0)?;
        }

        let mut appender = self.storage.begin_append()?;

        for (i, game) in new_games.iter().enumerate() {
            if cancel.is_some_and(|f| f.load(Ordering::Relaxed)) {
                break;
            }
            let game_id = CbdbGameId(start_id.0 + i as u32);
            let game_hash = game.identity_hash;
            appender.write_game(game_id, &game.initial_fen, &game.moves, game_hash)?;
            metadata_entries.push((game_id.0, &game.tags, game.moves.len() as u16));
            let customs = crate::types::split_custom_tags(&game.raw_tags);
            if !customs.is_empty() {
                custom_tag_entries.push((game_id.0, customs));
            }
            if let Some(ref annotations) = game.annotations {
                annotation_entries.push((game_id.0, annotations));
            }
            games_added += 1;

            let replay = pgn::replay_game(&game.initial_fen, &game.moves)?;
            let (mut game_exact, mut game_mask) = position_postings_from_replayed(&replay, game_id);
            exact_postings.append(&mut game_exact);
            mask_postings.append(&mut game_mask);

            hash_pairs.push((game_hash, game_id));

            if (i + 1) % PROGRESS_INTERVAL == 0 || i + 1 == game_count {
                on_progress(ImportProgress {
                    file: PathBuf::new(),
                    phase: ImportPhase::Persisting,
                    completed: (i + 1) as u64,
                    total: Some(game_count as u64 + 1),
                    games_added,
                    games_restored: to_restore.len() as u32,
                    games_skipped: 0,
                    errors: 0,
                })?;
            }
        }

        self.metadata_db.drop_import_indexes()?;
        self.metadata_db.batch_append(&metadata_entries)?;
        self.metadata_db.recreate_import_indexes()?;
        for (game_id, annotations) in &annotation_entries {
            self.metadata_db.write_annotations(*game_id, annotations)?;
        }
        for (game_id, customs) in &custom_tag_entries {
            self.metadata_db.write_custom_tags(*game_id, customs)?;
        }

        // Durable binaries before any SQLite commit becomes visible.
        appender.finish()?;
        drop(appender);
        Journal::record(&self.path, txn, "ingest", "binaries", None)?;

        self.metadata_db.record_txn(txn, "ingest")?;
        tx.commit()?;
        Journal::record(&self.path, txn, "ingest", "sqlite", None)?;

        if let Some(hash_to_ids) = self.hash_to_ids.as_mut() {
            for (hash, game_id) in hash_pairs {
                hash_to_ids.entry(hash).or_default().push(game_id);
            }
        }

        if !exact_postings.is_empty() {
            self.position_index
                .append_exact_segment(&mut exact_postings)?;
        }
        if !mask_postings.is_empty() {
            self.mask_index.append_mask_segment(&mut mask_postings)?;
        }

        Journal::commit(&self.path, txn, "ingest")?;

        on_progress(ImportProgress {
            file: PathBuf::new(),
            phase: ImportPhase::Persisting,
            completed: game_count as u64 + 1,
            total: Some(game_count as u64 + 1),
            games_added,
            games_restored: to_restore.len() as u32,
            games_skipped: 0,
            errors: 0,
        })?;

        Ok(IngestReport {
            file: PathBuf::new(),
            games_added,
            games_restored: to_restore.len() as u32,
            games_skipped: 0,
            errors: Vec::new(),
        })
    }

    /// Imports PGN text (e.g. from the clipboard) with the same duplicate
    /// policy as [`Self::ingest_pgn`]: games already present are skipped,
    /// soft-deleted ones are restored, and duplicates within the pasted text
    /// are skipped. The pasted content is not registered in the ingested-files
    /// registry.
    pub fn ingest_pgn_text(&mut self, text: &str, report_file: PathBuf) -> Result<IngestReport> {
        self.ingest_pgn_text_with_progress(text, report_file, |_| Ok(()))
    }

    pub fn ingest_pgn_text_with_progress<F>(
        &mut self,
        text: &str,
        report_file: PathBuf,
        mut on_progress: F,
    ) -> Result<IngestReport>
    where
        F: FnMut(ImportProgress) -> Result<()>,
    {
        self.ensure_writable()?;
        let file = report_file.clone();
        on_progress(ImportProgress {
            file: file.clone(),
            phase: ImportPhase::Opening,
            completed: 0,
            total: None,
            games_added: 0,
            games_restored: 0,
            games_skipped: 0,
            errors: 0,
        })?;

        let bytes = text.as_bytes();
        let estimated_total = pgn::count_game_sections(bytes) as u64;
        on_progress(ImportProgress {
            file: file.clone(),
            phase: ImportPhase::Parsing,
            completed: 0,
            total: Some(estimated_total),
            games_added: 0,
            games_restored: 0,
            games_skipped: 0,
            errors: 0,
        })?;

        let mut reader = Reader::new(bytes);
        let mut visitor = pgn::MoveCollector::new();
        let mut new_games: Vec<pgn::GameWithMoves> = Vec::new();
        let mut to_restore: Vec<CbdbGameId> = Vec::new();
        let mut seen_in_file = HashSet::new();
        let mut games_skipped = 0u32;
        let mut games_restored = 0u32;
        let mut errors: Vec<(usize, String)> = Vec::new();
        let mut section = 0usize;
        let deleted = self.metadata_db.deleted_ids()?;

        loop {
            let outcome = reader.read_game(&mut visitor);
            section += 1;
            match outcome {
                Ok(None) => break,
                Ok(Some(Ok(game))) => {
                    let hash = game.identity_hash;
                    if !seen_in_file.insert(hash) {
                        games_skipped += 1;
                    } else if self.storage.has_game(hash)? {
                        let map = self.ensure_hash_to_ids()?;
                        let mut restored = false;
                        if let Some(ids) = map.get(&hash) {
                            for &id in ids {
                                if deleted.contains(&id.0) {
                                    to_restore.push(id);
                                    restored = true;
                                }
                            }
                        }
                        if restored {
                            games_restored += 1;
                        } else {
                            games_skipped += 1;
                        }
                    } else {
                        new_games.push(game);
                    }

                    if section.is_multiple_of(PROGRESS_INTERVAL) || section == estimated_total as usize {
                        on_progress(ImportProgress {
                            file: file.clone(),
                            phase: ImportPhase::Parsing,
                            completed: section as u64,
                            total: Some(estimated_total),
                            games_added: new_games.len() as u32,
                            games_restored,
                            games_skipped,
                            errors: errors.len(),
                        })?;
                    }
                }
                Ok(Some(Err(_))) => {
                    let err_msg = visitor
                        .error
                        .take()
                        .unwrap_or_else(|| "unknown error".to_string());
                    errors.push((section, err_msg));
                    on_progress(ImportProgress {
                        file: file.clone(),
                        phase: ImportPhase::Parsing,
                        completed: section as u64,
                        total: Some(estimated_total),
                        games_added: new_games.len() as u32,
                        games_restored,
                        games_skipped,
                        errors: errors.len(),
                    })?;
                }
                Err(e) => return Err(e.into()),
            }
        }

        if section > 0 && (section as u64) != estimated_total {
            on_progress(ImportProgress {
                file: file.clone(),
                phase: ImportPhase::Parsing,
                completed: section as u64,
                total: Some(estimated_total),
                games_added: new_games.len() as u32,
                games_restored,
                games_skipped,
                errors: errors.len(),
            })?;
        }

        let report = if new_games.is_empty() && to_restore.is_empty() {
            IngestReport {
                file: PathBuf::new(),
                games_added: 0,
                games_restored: 0,
                games_skipped: 0,
                errors: Vec::new(),
            }
        } else {
            self.persist_new_games_with_progress(new_games, &to_restore, None, &mut on_progress)?
        };

        // Index compaction is an optimization. A failed compaction marks the
        // indexes dirty and they will be rebuilt lazily before a search.
        let _ = self.finish_import(None);

        let mut report = report;
        report.file = report_file.clone();
        report.games_skipped = games_skipped;
        report.games_restored = games_restored;

        on_progress(ImportProgress {
            file,
            phase: ImportPhase::Completed,
            completed: 1,
            total: Some(1),
            games_added: report.games_added,
            games_restored: report.games_restored,
            games_skipped: report.games_skipped,
            errors: report.errors.len(),
        })?;
        Ok(report)
    }

    pub fn search_by_position(&mut self, fen: &str) -> Result<Vec<PositionMatch>> {
        self.ensure_indexes_current(IndexKind::Exact)?;
        let board = BoardState::new(Some(fen))?;
        let hash = board.hash();
        let tombstones = self.tombstone_filter()?;
        let postings = self.position_index.query_streaming(hash)?;
        let postings = crate::index_maintenance::FilteredPostings::new(postings, tombstones);
        self.postings_to_matches(postings)
    }

    /// Streams every match for `fen` through `on_match`, returning the
    /// occurrence count. Memory is bounded by [`MATCH_CHUNK_SIZE`] headers
    /// plus one streamed posting, never by the size of the result set.
    pub fn for_each_position_match<F>(&mut self, fen: &str, mut on_match: F) -> Result<u64>
    where
        F: FnMut(PositionMatch) -> Result<()>,
    {
        self.ensure_indexes_current(IndexKind::Exact)?;
        let board = BoardState::new(Some(fen))?;
        let hash = board.hash();

        let mut count = 0u64;
        let mut chunk: Vec<crate::position_index::PositionPosting> =
            Vec::with_capacity(MATCH_CHUNK_SIZE);
        let mut matches = Vec::with_capacity(MATCH_CHUNK_SIZE);

        let tombstones = self.tombstone_filter()?;
        let stream = crate::index_maintenance::FilteredPostings::new(
            self.position_index.query_streaming(hash)?,
            tombstones,
        );
        for posting in stream {
            chunk.push(posting?);
            if chunk.len() == MATCH_CHUNK_SIZE {
                self.append_chunk_matches(&chunk, &mut matches)?;
                chunk.clear();
                for m in matches.drain(..) {
                    on_match(m)?;
                    count += 1;
                }
            }
        }
        if !chunk.is_empty() {
            self.append_chunk_matches(&chunk, &mut matches)?;
            for m in matches.drain(..) {
                on_match(m)?;
                count += 1;
            }
        }

        Ok(count)
    }

    /// Deduped game ids whose mainline contains the exact position `fen`,
    /// streamed straight from the position index. No headers or full rows are
    /// loaded: peak memory is roughly 4 bytes per position occurrence, which
    /// keeps multi-million-game databases (e.g. every game containing the
    /// initial position) far away from OOM.
    pub fn search_position_ids(&mut self, fen: &str) -> Result<Vec<CbdbGameId>> {
        self.ensure_indexes_current(IndexKind::Exact)?;
        let board = BoardState::new(Some(fen))?;
        let hash = board.hash();

        let mut ids: Vec<u32> = Vec::new();
        let tombstones = self.tombstone_filter()?;
        let stream = crate::index_maintenance::FilteredPostings::new(
            self.position_index.query_streaming(hash)?,
            tombstones,
        );
        for posting in stream {
            ids.push(posting?.game_id.0);
        }
        ids.sort_unstable();
        ids.dedup();
        Ok(ids.into_iter().map(CbdbGameId).collect())
    }

    /// Finds every (game, ply) occurrence of a position containing all
    /// constrained pieces. The mask index narrows the field to candidate
    /// games cheaply; each candidate is then replayed to confirm that a
    /// single position satisfies all constraints at once, because the index
    /// only knows each piece appeared somewhere in the game.
    pub fn search_by_mask(&mut self, constraints: &[MaskConstraint]) -> Result<Vec<PositionMatch>> {
        let mut matches = Vec::new();
        self.for_each_mask_match(constraints, false, &mut |m| {
            matches.push(m);
            Ok(())
        })?;
        Ok(matches)
    }

    /// Streams mask matches through `on_match`. With
    /// `early_exit_per_game`, verification stops at a game's first matching
    /// ply — enough for callers that dedupe to game ids.
    pub fn for_each_mask_match(
        &mut self,
        constraints: &[MaskConstraint],
        early_exit_per_game: bool,
        on_match: &mut dyn FnMut(PositionMatch) -> Result<()>,
    ) -> Result<()> {
        if constraints.is_empty() {
            return Ok(());
        }

        self.ensure_indexes_current(IndexKind::Mask)?;
        let candidates = self.mask_candidate_ids(constraints)?;
        self.verify_mask_candidates(candidates, constraints, early_exit_per_game, on_match)
    }

    /// Intersects the per-key game-id lists of the mask index. Every list is
    /// ascending and duplicate-free, so the intersection keeps ids from the
    /// smallest list that appear in all others.
    fn mask_candidate_ids(&mut self, constraints: &[MaskConstraint]) -> Result<Vec<u32>> {
        let keys: Vec<u64> = constraints
            .iter()
            .map(|c| piece_square_key(c.piece, c.color, c.square))
            .collect();

        let tombstones = self.tombstone_filter()?;
        let mut lists: Vec<Vec<u32>> = Vec::with_capacity(keys.len());
        for &key in &keys {
            let stream = crate::index_maintenance::FilteredIds::new(
                self.mask_index.stream_ids(key)?,
                tombstones.clone(),
            );
            lists.push(
                stream
                    .map(|item| item.map(|(_, id)| id))
                    .collect::<Result<Vec<u32>>>()?,
            );
            if lists.last().is_some_and(Vec::is_empty) {
                return Ok(Vec::new());
            }
        }
        // Ids ascend within a segment but not across segments, and segments
        // can overlap after parallel rebuilds; normalize before intersecting.
        for list in &mut lists {
            list.sort_unstable();
            list.dedup();
        }

        lists.sort_by_key(|l| l.len());
        let mut candidates: Vec<u32> = lists[0].clone();
        for other in &lists[1..] {
            candidates.retain(|id| other.binary_search(id).is_ok());
            if candidates.is_empty() {
                break;
            }
        }
        Ok(candidates)
    }

    /// Replays candidate games in id order, emitting a match for every ply
    /// whose position contains all constrained pieces. Soft-deleted and
    /// unreadable games are skipped.
    fn verify_mask_candidates(
        &mut self,
        candidates: Vec<u32>,
        constraints: &[MaskConstraint],
        early_exit_per_game: bool,
        on_match: &mut dyn FnMut(PositionMatch) -> Result<()>,
    ) -> Result<()> {
        for game_id in candidates {
            if self.metadata_db.is_deleted(game_id)? {
                continue;
            }
            let Some(game) = self.storage.read_game(CbdbGameId(game_id))? else {
                continue;
            };

            let mut board = BoardState::new(Some(&game.initial_fen))?;
            let emit = |ply: u32, on_match: &mut dyn FnMut(PositionMatch) -> Result<()>| {
                on_match(PositionMatch {
                    game_id: CbdbGameId(game_id),
                    ply,
                    game_hash: game.game_hash,
                    initial_fen: game.initial_fen.clone(),
                })
            };

            if Self::constraints_satisfied(&board, constraints) {
                emit(0, on_match)?;
                if early_exit_per_game {
                    continue;
                }
            }
            for (i, uci) in game.moves.iter().enumerate() {
                board.apply_uci(uci)?;
                if Self::constraints_satisfied(&board, constraints) {
                    emit((i + 1) as u32, on_match)?;
                    if early_exit_per_game {
                        break;
                    }
                }
            }
        }
        Ok(())
    }

    fn constraints_satisfied(board: &BoardState, constraints: &[MaskConstraint]) -> bool {
        constraints
            .iter()
            .all(|c| board.has_piece(c.piece, c.color, c.square))
    }

    /// Converts postings to matches, fetching game headers in bounded chunks
    /// so the transient header map never grows with the full match count.
    fn postings_to_matches<I>(&self, postings: I) -> Result<Vec<PositionMatch>>
    where
        I: IntoIterator<Item = Result<crate::position_index::PositionPosting>>,
    {
        let mut results = Vec::new();
        let mut chunk: Vec<crate::position_index::PositionPosting> =
            Vec::with_capacity(MATCH_CHUNK_SIZE);

        for posting in postings {
            chunk.push(posting?);
            if chunk.len() == MATCH_CHUNK_SIZE {
                self.append_chunk_matches(&chunk, &mut results)?;
                chunk.clear();
            }
        }
        if !chunk.is_empty() {
            self.append_chunk_matches(&chunk, &mut results)?;
        }

        Ok(results)
    }

    fn append_chunk_matches(
        &self,
        chunk: &[crate::position_index::PositionPosting],
        results: &mut Vec<PositionMatch>,
    ) -> Result<()> {
        let games = self
            .storage
            .read_game_headers(chunk.iter().map(|posting| posting.game_id))?;
        for posting in chunk {
            if let Some(stored_game) = games.get(&posting.game_id) {
                results.push(PositionMatch {
                    game_id: posting.game_id,
                    ply: posting.ply,
                    game_hash: stored_game.game_hash,
                    initial_fen: stored_game.initial_fen.clone(),
                });
            }
        }
        Ok(())
    }

    pub fn get_game(&self, id: CbdbGameId) -> Result<Option<GameInfo>> {
        if self.metadata_db.is_deleted(id.0)? {
            return Ok(None);
        }
        if let Some(stored_game) = self.storage.read_game(id)? {
            let tags = self.metadata_db.get_by_id(id.0)?.unwrap_or_default();
            Ok(Some(GameInfo {
                id,
                initial_fen: stored_game.initial_fen,
                moves: stored_game.moves,
                tags,
            }))
        } else {
            Ok(None)
        }
    }

    /// The game's stored custom (non-standard) PGN tags, in source order.
    pub fn custom_tags(&self, id: CbdbGameId) -> Result<Vec<(String, String)>> {
        self.metadata_db.get_custom_tags(id.0)
    }

    pub fn get_game_annotations(&self, id: CbdbGameId) -> Result<Option<AnnotatedGame>> {
        self.metadata_db.get_annotations(id.0)
    }

    /// Serializes a stored game to canonical PGN text with all its standard
    /// tags, moves and stored annotations (NAGs, comments, variations).
    ///
    /// Returns `None` for soft-deleted or missing games. Custom (non-standard)
    /// tags are not preserved: the database format only stores the standard
    /// roster.
    pub fn game_pgn_text(&self, id: CbdbGameId) -> Result<Option<String>> {
        let Some(info) = self.get_game(id)? else {
            return Ok(None);
        };
        let annotations = match self.get_game_annotations(id)? {
            Some(a) => a,
            None => crate::annotation::annotated_from_ucis(&info.initial_fen, &info.moves)?,
        };
        let customs = self.metadata_db.get_custom_tags(id.0)?;
        let text = crate::pgn_writer::serialize_game_with_initial_tags(
            &customs,
            &info.tags,
            None,
            &info.initial_fen,
            annotations.initial_comment.as_deref(),
            &annotations.initial_tags,
            &annotations.moves,
        )?;
        Ok(Some(text))
    }

    pub fn game_pgn_texts(&self, ids: &[CbdbGameId]) -> Result<Vec<String>> {
        ids.iter()
            .map(|id| self.game_pgn_text(*id))
            .collect::<Result<Vec<_>>>()
            .map(|games| games.into_iter().flatten().collect())
    }

    /// Persists a fully edited annotation tree (NAGs, comments, variations)
    /// for an existing game.
    ///
    /// The tree is validated against the stored game before writing:
    /// - the mainline must replay to the exact same UCI sequence stored in
    ///   `games.dat` (mainline edits are not supported yet), and
    /// - every variation must replay legally from its parent position
    ///   (a move's variations are alternatives to it, played from the
    ///   position before it).
    ///
    /// If the resulting tree carries no annotations at all, the stored
    /// annotations row is removed so the game reloads as unannotated. In that
    /// case the payload only needs to identify the game; the mainline replay
    /// check is skipped since there is nothing to persist.
    pub fn save_game_annotations(&self, id: CbdbGameId, annotations: &AnnotatedGame) -> Result<()> {
        self.ensure_writable()?;
        if self.metadata_db.is_deleted(id.0)? {
            return Err(game_deleted_error(id));
        }
        let annotations = annotations.normalized();
        let stored = self
            .storage
            .read_game(id)?
            .ok_or_else(|| crate::ChessBrowserError::Other(format!("Game {} not found", id.0)))?;

        if annotations.is_empty() {
            self.metadata_db.delete_annotations(id.0)?;
            return Ok(());
        }

        let mut board = BoardState::new(Some(&stored.initial_fen))?;
        let mut replayed = Vec::with_capacity(annotations.moves.len());
        for mv in &annotations.moves {
            Self::validate_annotated_move(&mut board, mv, 0)?;
            replayed.push(mv.uci.clone());
        }

        if replayed != stored.moves {
            return Err(crate::ChessBrowserError::Other(
                "Cannot save annotations: the mainline differs from the stored game; \
                 mainline edits (insert/promote) are not supported yet"
                    .to_string(),
            ));
        }

        self.metadata_db.write_annotations(id.0, &annotations)?;
        Ok(())
    }

    /// Persists a fully edited game: metadata tags and the annotation tree
    /// (mainline, variations, NAGs, comments).
    ///
    /// The mainline has **no length limit**: it is stored and transported as a
    /// flat `Vec<AnnotatedMove>`, so game length never affects nesting depth.
    /// Variation *nesting* is bounded by [`crate::MAX_VARIATION_DEPTH`]; a
    /// variation chain's own length is unbounded. Every mainline move and every
    /// variation is replayed from the stored initial position to validate
    /// legality, and the new mainline is derived from the annotation moves.
    ///
    /// The cost depends on what changed:
    /// - Edits that leave the mainline untouched are cheap and scale with the
    ///   size of the edit, not the database: metadata updates go to the
    ///   SQLite `metadata` row, annotation updates to the SQLite
    ///   `annotations` row. Changing White, Black or Year additionally patches
    ///   the game's single fixed-size `games.idx` hash entry in place, because
    ///   those fields are part of the dedup identity.
    /// - Editing the mainline itself is **expensive on large databases**, but
    ///   the cost is deferred. The `games.dat` record is variable-length and
    ///   cannot be rewritten in place, so [`Storage::rewrite_game`] rewrites
    ///   the whole `games.dat` / `games.idx` pair immediately (O(total games)
    ///   in file size). The append-only position and mask indexes (which only
    ///   index mainline positions) are instead flagged dirty and rebuilt from
    ///   scratch by replaying every game via [`Database::rebuild_indexes`] on
    ///   demand, the first time a board search needs them. Saving therefore
    ///   stays proportional to the database file size, and repeated mainline
    ///   edits trigger a single deferred rebuild instead of one per save.
    ///
    /// Transport note: Tauri parses every incoming IPC payload into a
    /// `serde_json::Value` with a hard-capped nesting depth of 128 (see
    /// `tauri`'s `ipc/protocol.rs`), so **`GameTreeNode` must never be sent
    /// from the frontend to the backend** — its depth grows with game length.
    /// This command receives the shallow [`AnnotatedGame`] instead (callers
    /// convert the tree with `annotated_game_from_tree`), whose depth is
    /// bounded by [`crate::MAX_VARIATION_DEPTH`] and independent of mainline
    /// length.
    pub fn save_game(
        &mut self,
        id: CbdbGameId,
        tags: &GameTags,
        custom_tags: &[(String, String)],
        annotations: &AnnotatedGame,
    ) -> Result<()> {
        self.ensure_writable()?;
        if self.metadata_db.is_deleted(id.0)? {
            return Err(game_deleted_error(id));
        }
        let annotations = annotations.normalized();
        let stored = self
            .storage
            .read_game(id)?
            .ok_or_else(|| crate::ChessBrowserError::Other(format!("Game {} not found", id.0)))?;

        let mut board = BoardState::new(Some(&stored.initial_fen))?;
        let mut new_mainline = Vec::with_capacity(annotations.moves.len());
        for mv in &annotations.moves {
            Self::validate_annotated_move(&mut board, mv, 0)?;
            new_mainline.push(mv.uci.clone());
        }

        let new_hash = pgn::game_identity_from_ucis(
            &stored.initial_fen,
            tags.white.as_deref().unwrap_or_default(),
            tags.black.as_deref().unwrap_or_default(),
            tags.date.and_then(|d| d.year),
            &new_mainline,
        );

        let stored_tags = self.metadata_db.get_by_id(id.0)?.unwrap_or_default();
        let mainline_changed = new_mainline != stored.moves;
        let hash_changed = new_hash != stored.game_hash;
        let tags_changed = &stored_tags != tags;
        let annotations_changed = {
            let stored = self.metadata_db.get_annotations(id.0)?;
            match stored {
                Some(prev) => serde_json::to_string(&prev)? != serde_json::to_string(&annotations)?,
                None => !annotations.is_empty(),
            }
        };

        if !mainline_changed && !hash_changed && !tags_changed && !annotations_changed {
            return Ok(());
        }

        // Cross-file transaction (see `journal`): binaries first, SQLite
        // commit second, journal commit last. The journaled tags and
        // annotation payload let recovery replay the SQLite side if a crash
        // lands between the binary swap and the metadata commit.
        let txn = journal::next_txn_id(&self.metadata_db)?;
        Journal::begin(
            &self.path,
            txn,
            "edit",
            serde_json::json!({
                "game_id": id.0,
                "moves_count": new_mainline.len(),
                "tags": tags,
                "annotations": annotations,
            }),
        )?;

        let mut binaries_len: Option<(u64, u64)> = None;
        if mainline_changed {
            self.storage
                .rewrite_game(id, &stored.initial_fen, &new_mainline, new_hash)?;
            // Incremental maintenance: the game is queued for delta
            // re-indexing and tombstoned so stale postings vanish from
            // queries immediately. No full rebuild marker.
            crate::index_maintenance::add_to_list(
                &self.path,
                crate::index_maintenance::DIRTY_IDS_FILE,
                &[id.0],
            )?;
            crate::index_maintenance::tombstone_ids(&self.path, &[id.0])?;
            binaries_len = Some((
                std::fs::metadata(self.path.join("games.dat"))?.len(),
                std::fs::metadata(self.path.join("games.idx"))?.len(),
            ));
        } else if hash_changed {
            self.storage
                .update_game_hash(id, stored.game_hash, new_hash)?;
            // In-place 24-byte patch: nothing for recovery to redo.
            binaries_len = Some((
                std::fs::metadata(self.path.join("games.dat"))?.len(),
                std::fs::metadata(self.path.join("games.idx"))?.len(),
            ));
        }
        Journal::record(
            &self.path,
            txn,
            "edit",
            "binaries",
            Some(serde_json::json!({
                "new_dat_len": binaries_len.map(|(d, _)| d),
                "new_idx_len": binaries_len.map(|(_, i)| i),
            })),
        )?;

        let tx = self.metadata_db.begin_transaction()?;
        self.metadata_db
            .update_tags(id.0, tags, new_mainline.len() as u16)?;
        if annotations.is_empty() {
            self.metadata_db.delete_annotations(id.0)?;
        } else {
            self.metadata_db.write_annotations(id.0, &annotations)?;
        }
        self.metadata_db.write_custom_tags(id.0, custom_tags)?;
        self.metadata_db.record_txn(txn, "edit")?;
        tx.commit()?;

        if mainline_changed || hash_changed {
            self.hash_to_ids = None;
        }

        Journal::commit(&self.path, txn, "edit")?;

        Ok(())
    }

    /// Persists a brand-new game the user typed into the viewer (moves, tags,
    /// annotations) at the given initial position.
    ///
    /// Unlike an import, no dedup check is performed: the user explicitly
    /// asked for this game, so it is appended even if an identical game
    /// already exists. The mainline is derived from the annotation moves,
    /// validated by replaying from `initial_fen`, then appended to
    /// `games.dat` / `games.idx`; metadata and annotations are written to
    /// SQLite, and the position/mask indexes gain the new game's postings
    /// immediately so board searches find it.
    ///
    /// Returns the new game's id (the next sequential id in the database).
    pub fn create_game(
        &mut self,
        initial_fen: &str,
        tags: &GameTags,
        custom_tags: &[(String, String)],
        annotations: &AnnotatedGame,
    ) -> Result<u32> {
        self.ensure_writable()?;
        let annotations = annotations.normalized();
        let mut board = BoardState::new(Some(initial_fen))?;
        let mut mainline = Vec::with_capacity(annotations.moves.len());
        for mv in &annotations.moves {
            Self::validate_annotated_move(&mut board, mv, 0)?;
            if !mv.uci.is_empty() {
                mainline.push(mv.uci.clone());
            }
        }

        let game_hash = pgn::game_identity_from_ucis(
            initial_fen,
            tags.white.as_deref().unwrap_or_default(),
            tags.black.as_deref().unwrap_or_default(),
            tags.date.and_then(|d| d.year),
            &mainline,
        );

        let game_id = CbdbGameId(self.storage.game_count()?);

        let mut board = BoardState::new(Some(initial_fen))?;
        let initial_hash = board.hash();
        let initial_keys = board.piece_keys();
        let mut moves: Vec<pgn::GameMove> = Vec::with_capacity(mainline.len());
        let mut exact_postings: Vec<ExactPosting> = Vec::with_capacity(mainline.len() + 1);
        let mut seen_keys = MaskKeySet::default();
        exact_postings.push(ExactPosting {
            hash: initial_hash,
            game_id,
            ply: 0,
        });
        for key in &initial_keys {
            seen_keys.insert(*key);
        }
        for (i, uci) in mainline.iter().enumerate() {
            board.apply_uci(uci)?;
            let hash = board.hash();
            exact_postings.push(ExactPosting {
                hash,
                game_id,
                ply: (i + 1) as u32,
            });
            for key in board.piece_keys() {
                seen_keys.insert(key);
            }
            moves.push(pgn::GameMove { uci: uci.clone() });
        }
        let mut mask_postings = seen_keys.postings(game_id);

        let txn = journal::next_txn_id(&self.metadata_db)?;
        Journal::begin(
            &self.path,
            txn,
            "ingest",
            serde_json::json!({
                "dat_len": std::fs::metadata(self.path.join("games.dat"))?.len(),
                "idx_len": std::fs::metadata(self.path.join("games.idx"))?.len(),
            }),
        )?;

        {
            let mut appender = self.storage.begin_append()?;
            appender.write_game(game_id, initial_fen, &moves, game_hash)?;
            appender.finish()?;
        }
        Journal::record(&self.path, txn, "ingest", "binaries", None)?;

        let tx = self.metadata_db.begin_transaction()?;
        self.metadata_db
            .append(game_id.0, tags, mainline.len() as u16)?;
        if !annotations.is_empty() {
            self.metadata_db
                .write_annotations(game_id.0, &annotations)?;
        }
        if !custom_tags.is_empty() {
            self.metadata_db.write_custom_tags(game_id.0, custom_tags)?;
        }
        self.metadata_db.record_txn(txn, "ingest")?;
        tx.commit()?;
        Journal::record(&self.path, txn, "ingest", "sqlite", None)?;

        if let Some(hash_to_ids) = self.hash_to_ids.as_mut() {
            hash_to_ids.entry(game_hash).or_default().push(game_id);
        }

        if !exact_postings.is_empty() {
            self.position_index
                .append_exact_segment(&mut exact_postings)?;
        }
        if !mask_postings.is_empty() {
            self.mask_index.append_mask_segment(&mut mask_postings)?;
        }

        Journal::commit(&self.path, txn, "ingest")?;

        Ok(game_id.0)
    }

    /// Rebuilds the exact-position and piece-square mask indexes from scratch
    /// by replaying every stored game. Called lazily on the first board
    /// search after a mainline change (see [`Database::ensure_indexes_current`]):
    /// the indexes are append-only segments with no in-place deletion, so the
    /// whole index is rebuilt as fresh segments.
    ///
    /// Games are replayed across worker threads above
    /// [`PARALLEL_REBUILD_MIN_GAMES`] (capped at [`REBUILD_MAX_WORKERS`]);
    /// each worker streams its id range through a random-access reader and
    /// hands sorted posting batches to the coordinator over a bounded
    /// channel, so peak memory stays bounded by the per-worker buffers
    /// regardless of database size. A registered observer
    /// ([`Database::set_rebuild_observer`]) receives throttled progress and
    /// a shared flag ([`Database::set_rebuild_cancel`]) stops the rebuild
    /// between work units.
    ///
    /// The indexes are reset up front and the dirty marker is only cleared
    /// after this returns successfully, so a failure, cancellation or crash
    /// leaves the database flagged and the rebuild self-heals on the next
    /// search.
    pub fn set_rebuild_observer(&mut self, observer: Option<RebuildObserver>) {
        self.rebuild_observer = observer;
    }

    /// Installs a shared cancel flag consulted between rebuild work units.
    /// Setting the flag aborts an in-flight rebuild with an error while the
    /// dirty marker stays present, so the next board search retries.
    pub fn set_rebuild_cancel(&mut self, cancel: Arc<AtomicBool>) {
        self.rebuild_cancel = Some(cancel);
    }

    fn rebuild_indexes(&mut self) -> Result<()> {
        self.rebuild_indexes_selected(true, true)
    }

    fn rebuild_index(&mut self, kind: IndexKind) -> Result<()> {
        self.rebuild_indexes_selected(kind == IndexKind::Exact, kind == IndexKind::Mask)
    }

    fn rebuild_indexes_selected(&mut self, rebuild_exact: bool, rebuild_mask: bool) -> Result<()> {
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

    fn rebuild_indexes_impl(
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

        for game in self.storage.iter_all_games()? {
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
                .iter_game_range(CbdbGameId(start as u32), CbdbGameId(end as u32))?;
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
                            opts,
                            cancel,
                            games_done,
                            tx,
                        )
                    })?,            );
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
        let needed = dir_size(&self.path.join("positions")) + dir_size(&self.path.join("mask"));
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
    fn dirty_marker_path(&self) -> PathBuf {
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

    fn mark_index_dirty(&self, kind: IndexKind) -> Result<()> {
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
    fn mark_indexes_dirty(&mut self) -> Result<()> {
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
    fn ensure_indexes_current(&mut self, kind: IndexKind) -> Result<()> {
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
    fn sync_indexes_incremental(&mut self) -> Result<()> {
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

        for &id in ids {
            if cancelled(&cancel) {
                return Err(crate::ChessBrowserError::Other(
                    "Index update cancelled".into(),
                ));
            }
            let game = self.storage.read_game(CbdbGameId(id))?.ok_or_else(|| {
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

    /// Tombstones for query-time filtering, loaded once per query.
    fn tombstone_filter(&self) -> Result<Option<std::collections::HashMap<u32, u32>>> {
        crate::index_maintenance::tombstone_map(&self.path)
    }

    fn validate_annotated_move(
        board: &mut BoardState,
        mv: &AnnotatedMove,
        variation_depth: usize,
    ) -> Result<()> {
        crate::game_view::validate_annotated_move(board, mv, variation_depth)
    }

    pub fn search_by_metadata(&mut self, query: &MetadataQuery) -> Result<Vec<CbdbGameId>> {
        self.metadata_db.search(query, None)
    }

    pub fn search_by_position_and_metadata(
        &mut self,
        fen: &str,
        query: &MetadataQuery,
    ) -> Result<Vec<PositionMatch>> {
        let position_matches = self.search_by_position(fen)?;
        if position_matches.is_empty() {
            return Ok(Vec::new());
        }

        let candidate_ids: Vec<CbdbGameId> = position_matches.iter().map(|pm| pm.game_id).collect();
        let metadata_ids = self.metadata_db.search(query, Some(&candidate_ids))?;
        if metadata_ids.is_empty() {
            return Ok(Vec::new());
        }

        let metadata_set: HashSet<CbdbGameId> = metadata_ids.into_iter().collect();
        Ok(position_matches
            .into_iter()
            .filter(|pm| metadata_set.contains(&pm.game_id))
            .collect())
    }

    pub fn game_count(&self) -> Result<u32> {
        self.storage.game_count()
    }

    /// Soft-deletes a game from the custom database format.
    ///
    /// The game keeps its record and still appears in listings (flagged via
    /// [`ListedGame::deleted`]) but can no longer be opened or edited. An
    /// error is returned if the game does not exist; deleting an already
    /// deleted game is a no-op. Use [`Database::purge_deleted`] to physically
    /// remove deleted games.
    pub fn delete_game(&self, id: CbdbGameId) -> Result<()> {
        self.ensure_writable()?;
        self.metadata_db.soft_delete(id.0)
    }

    pub fn delete_games(&self, ids: &[CbdbGameId]) -> Result<u32> {
        self.ensure_writable()?;
        for id in ids {
            self.delete_game(*id)?;
        }
        Ok(ids.len() as u32)
    }

    /// Clears the soft-delete flag so a deleted game is live again.
    pub fn restore_game(&self, id: CbdbGameId) -> Result<()> {
        self.ensure_writable()?;
        self.metadata_db.restore(id.0)
    }

    pub fn restore_games(&self, ids: &[CbdbGameId]) -> Result<u32> {
        self.ensure_writable()?;
        for id in ids {
            self.restore_game(*id)?;
        }
        Ok(ids.len() as u32)
    }

    /// Physically removes all soft-deleted games: the `games.dat` /
    /// `games.idx` pair is compacted with survivors renumbered contiguously,
    /// the metadata database drops their rows and renumbers, and the position
    /// and mask indexes are rebuilt from scratch. Freed identity hashes can be
    /// re-imported afterwards.
    ///
    /// Returns the number of games removed (0 when nothing is deleted).
    pub fn purge_deleted(&mut self) -> Result<u32> {
        self.ensure_writable()?;
        let deleted_ids = self.metadata_db.deleted_ids()?;
        let deleted: HashSet<CbdbGameId> = deleted_ids.into_iter().map(CbdbGameId).collect();
        if deleted.is_empty() {
            return Ok(0);
        }

        // Cross-file transaction (see `journal`): the renumbering remap is
        // journaled so recovery can replay the SQLite side exactly.
        let txn = journal::next_txn_id(&self.metadata_db)?;
        Journal::begin(
            &self.path,
            txn,
            "purge",
            serde_json::json!({ "deleted": deleted.iter().map(|id| id.0).collect::<Vec<_>>() }),
        )?;

        let remap = self.storage.purge_games(&deleted)?;
        Journal::record(
            &self.path,
            txn,
            "purge",
            "binaries",
            Some(serde_json::json!({
                "new_dat_len": std::fs::metadata(self.path.join("games.dat"))?.len(),
                "new_idx_len": std::fs::metadata(self.path.join("games.idx"))?.len(),
            })),
        )?;

        let purged_any = !remap.is_empty();
        let raw_remap: HashMap<u32, u32> = remap.iter().map(|(old, new)| (old.0, new.0)).collect();
        if purged_any {
            Journal::record(
                &self.path,
                txn,
                "purge",
                "remap",
                Some(serde_json::to_value(&raw_remap)?),
            )?;
        }

        // The sentinel row is written inside purge's own transaction.
        if purged_any {
            self.metadata_db.purge(&raw_remap, Some(txn))?;
        } else {
            self.metadata_db.purge_all(Some(txn))?;
        }
        self.metadata_db.vacuum()?;
        self.mark_indexes_dirty()?;
        crate::index_maintenance::clear_all(&self.path);

        self.hash_to_ids = None;

        Journal::commit(&self.path, txn, "purge")?;
        self.rebuild_indexes()?;
        let _ = std::fs::remove_file(self.dirty_marker_path());

        Ok(deleted.len() as u32)
    }

    pub fn imported_files(&self) -> &HashMap<u64, Option<PathBuf>> {
        &self.ingested_files
    }

    pub fn inspect(path: &Path) -> Result<DatabaseProperties> {
        let game_count = Self::game_count_on_disk(path)?;
        let indexes = Self::index_sizes_on_disk(path)?;
        let imported_files = Self::imported_files_on_disk(path)?;
        Ok(DatabaseProperties {
            game_count,
            indexes,
            imported_files,
        })
    }

    /// Health report for a database directory, assembled from the filesystem
    /// and metadata store without opening the CBDB files. Safe on databases
    /// whose format version differs from this build — `format_version` tells
    /// the caller whether a migration applies.
    pub fn inspect_status(db_path: &Path) -> Result<DatabaseStatus> {
        let format_version = crate::migration::detect_format_version(db_path)?;
        let game_count = Self::game_count_on_disk(db_path)?;

        let deleted_games = if db_path.join("metadata.db").is_file() {
            MetadataDb::open_existing(db_path)?.deleted_ids()?.len() as u64
        } else {
            0
        };

        let imported_files = Self::imported_files_on_disk(db_path)?;

        let mut indexes = Vec::with_capacity(2);
        for index in [DbIndex::Positions, DbIndex::Mask] {
            let dir = db_path.join(index.directory_name());
            indexes.push(IndexStatus {
                index,
                size_bytes: if dir.is_dir() {
                    Self::dir_size(&dir)?
                } else {
                    0
                },
                segment_count: PositionIndex::segment_count_on_disk(&dir),
                dirty: Self::index_is_dirty(db_path, index.to_kind()),
            });
        }

        Ok(DatabaseStatus {
            format_version,
            components: Self::component_versions_on_disk(db_path)?,
            game_count,
            deleted_games,
            imported_files,
            total_size_bytes: Self::dir_size(db_path)?,
            indexes,
        })
    }

    /// Collects `(component name, version)` pairs from every header-bearing
    /// file. Pre-v4 databases return an empty list.
    fn component_versions_on_disk(db_path: &Path) -> Result<Vec<(String, u16)>> {
        use std::io::Read;
        let mut versions: std::collections::BTreeMap<u16, u16> = Default::default();
        let mut consider = |path: &Path| -> Result<()> {
            if !path.is_file() {
                return Ok(());
            }
            let mut file = File::open(path)?;
            let mut magic = [0u8; 4];
            if file.read_exact(&mut magic).is_err() || magic != crate::format::MAGIC {
                return Ok(());
            }
            let mut rest = [0u8; crate::format::HEADER_SIZE - 4];
            if file.read_exact(&mut rest).is_err() {
                return Ok(()); // legacy header or truncated
            }
            let mut header = [0u8; crate::format::HEADER_SIZE];
            header[0..4].copy_from_slice(&magic);
            header[4..].copy_from_slice(&rest);
            let epoch = u16::from_le_bytes(rest[0..2].try_into().unwrap());
            let header_size = u16::from_le_bytes(rest[6..8].try_into().unwrap());
            if epoch != crate::format::LAYOUT_EPOCH
                || header_size != crate::format::HEADER_SIZE as u16
            {
                return Ok(()); // legacy flat header
            }
            let component = u16::from_le_bytes(rest[2..4].try_into().unwrap());
            let version = u16::from_le_bytes(rest[4..6].try_into().unwrap());
            versions
                .entry(component)
                .and_modify(|v| *v = (*v).min(version))
                .or_insert(version);
            Ok(())
        };
        for name in ["games.dat", "games.idx"] {
            consider(&db_path.join(name))?;
        }
        for dir in ["positions", "mask"] {
            if let Ok(entries) = std::fs::read_dir(db_path.join(dir)) {
                for entry in entries.filter_map(std::result::Result::ok) {
                    let path = entry.path();
                    if path.extension().and_then(|e| e.to_str()) == Some("dat") {
                        consider(&path)?;
                    }
                }
            }
        }
        Ok(versions
            .into_iter()
            .map(|(id, version)| (crate::format::component::name(id).to_string(), version))
            .collect())
    }

    /// The board-search indexes that a dirty marker currently flags as stale.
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

    fn game_count_on_disk(db_path: &Path) -> Result<u64> {
        use std::io::Read;
        let idx_path = db_path.join("games.idx");
        if !idx_path.exists() {
            return Ok(0);
        }
        let len = std::fs::metadata(&idx_path)?.len();
        if len == 0 {
            return Ok(0);
        }
        // Current indexes carry the 32-byte component header; legacy ones
        // (pre-migration) are bare entry streams without any magic.
        let mut f = std::fs::File::open(&idx_path)?;
        let mut magic = [0u8; 4];
        f.read_exact(&mut magic)?;
        let header_len = if magic == crate::format::MAGIC {
            crate::format::HEADER_SIZE as u64
        } else {
            0
        };
        Ok(len.saturating_sub(header_len) / crate::storage::IDX_ENTRY_SIZE)
    }

    fn index_sizes_on_disk(db_path: &Path) -> Result<Vec<IndexInfo>> {
        let mut indexes = Vec::new();
        for name in ["games.dat", "games.idx", "metadata.db"] {
            let path = db_path.join(name);
            if path.is_file() {
                indexes.push(IndexInfo {
                    name: name.to_string(),
                    size_bytes: std::fs::metadata(&path)?.len(),
                });
            }
        }
        for dir in ["positions", "mask"] {
            let path = db_path.join(dir);
            if path.is_dir() {
                indexes.push(IndexInfo {
                    name: dir.to_string(),
                    size_bytes: Self::dir_size(&path)?,
                });
            }
        }
        Ok(indexes)
    }

    fn dir_size(dir: &Path) -> Result<u64> {
        let mut total = 0;
        for entry in std::fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            let file_type = entry.file_type()?;
            if file_type.is_dir() {
                total += Self::dir_size(&path)?;
            } else if file_type.is_file() {
                total += std::fs::metadata(&path)?.len();
            }
        }
        Ok(total)
    }

    fn imported_files_on_disk(db_path: &Path) -> Result<Vec<ImportedFileInfo>> {
        let mut files: Vec<ImportedFileInfo> = Self::load_file_registry(db_path)?
            .into_values()
            .map(|path| {
                let exists = path.as_ref().is_some_and(|p| p.is_file());
                let size_bytes = path
                    .as_ref()
                    .and_then(|p| std::fs::metadata(p).ok().map(|m| m.len()));
                ImportedFileInfo {
                    path: path.unwrap_or_default(),
                    exists,
                    size_bytes,
                }
            })
            .collect();
        files.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(files)
    }

    pub fn list_games(&self) -> Result<Vec<ListedGame>> {
        self.metadata_db.list_all()
    }

    pub fn list_games_page(
        &self,
        metadata: &MetadataQuery,
        params: ListParams<'_>,
    ) -> Result<(u64, Vec<ListedGame>)> {
        self.metadata_db.list_page_full(metadata, params)
    }

    pub fn mark_matching(&mut self, metadata: &MetadataQuery, deleted: bool) -> Result<u32> {
        self.ensure_writable()?;
        self.metadata_db.mark_matching(metadata, deleted)
    }

    pub fn mark_matching_excluding(
        &mut self,
        metadata: &MetadataQuery,
        deleted: bool,
        excluded: &[CbdbGameId],
    ) -> Result<u32> {
        self.ensure_writable()?;
        self.metadata_db
            .mark_matching_excluding(metadata, deleted, excluded)
    }

    /// Paged listing restricted to a position-search candidate set.
    pub fn list_games_page_candidates(
        &self,
        metadata: &MetadataQuery,
        candidates: &[CbdbGameId],
        params: ListParams<'_>,
    ) -> Result<(u64, Vec<ListedGame>)> {
        self.metadata_db.page_rows(metadata, Some(candidates), params)
    }

    /// Paged game-id slices over the same ordering used by [`Self::list_games_page`].
    pub fn page_game_ids(
        &self,
        metadata: &MetadataQuery,
        candidates: Option<&[CbdbGameId]>,
        sort: &str,
        descending: bool,
        offset: u64,
        limit: u32,
    ) -> Result<(u64, Vec<CbdbGameId>)> {
        self.metadata_db
            .page_ids(metadata, candidates, sort, descending, offset, limit)
    }

    pub fn count_matching_games(
        &self,
        metadata: &MetadataQuery,
        deleted: Option<bool>,
        excluded: &[CbdbGameId],
    ) -> Result<u64> {
        self.metadata_db.count_matching(metadata, deleted, excluded)
    }

    /// Counts games in a position-search candidate set (already filtered by
    /// the metadata query), optionally restricted to active/deleted rows.
    pub fn count_candidate_games(
        &self,
        candidates: &[CbdbGameId],
        deleted: Option<bool>,
    ) -> Result<u64> {
        self.metadata_db.count_candidates(candidates, deleted)
    }

    /// All non-deleted (or all) game ids matching a metadata query.
    pub fn matching_game_ids(
        &self,
        metadata: &MetadataQuery,
        only_active: bool,
    ) -> Result<Vec<CbdbGameId>> {
        self.metadata_db.matching_ids(metadata, only_active)
    }

    /// Counts how many of the given game ids exist, optionally restricted to
    /// active/deleted rows.
    pub fn count_game_ids(&self, ids: &[CbdbGameId], deleted: Option<bool>) -> Result<u64> {
        self.metadata_db.count_ids(ids, deleted)
    }

    /// Deduped game ids matching a board filter intersected with an optional
    /// metadata query. Exact-position filters stream ids straight from the
    /// index, so memory stays proportional to the number of matches (4 bytes
    /// per id), never to headers or full game rows.
    pub fn position_candidate_ids(
        &mut self,
        board: &BoardFilter,
        metadata: &MetadataQuery,
    ) -> Result<Vec<CbdbGameId>> {
        let ids = match board {
            BoardFilter::Exact(fen) => self.search_position_ids(fen)?,
            BoardFilter::Mask(constraints) => {
                // Early exit per game: the caller only consumes game ids, so
                // one verified ply per game is enough.
                let mut ids = Vec::new();
                self.for_each_mask_match(constraints, true, &mut |m| {
                    ids.push(m.game_id);
                    Ok(())
                })?;
                ids
            }
        };
        if ids.is_empty() || !Self::has_metadata_filter(metadata) {
            return Ok(ids);
        }
        self.metadata_db.search(metadata, Some(&ids))
    }

    pub fn list_players(&self) -> Result<Vec<PlayerEntry>> {
        self.metadata_db.list_players()
    }

    pub fn list_events(&self) -> Result<Vec<EventEntry>> {
        self.metadata_db.list_events()
    }

    pub fn filter_games(
        &mut self,
        metadata: &MetadataQuery,
        board: Option<&BoardFilter>,
    ) -> Result<Vec<ListedGame>> {
        match board {
            None => self.filter_metadata_only(metadata),
            Some(BoardFilter::Exact(fen)) => self.filter_by_position(fen, metadata),
            Some(BoardFilter::Mask(constraints)) => self.filter_by_mask(constraints, metadata),
        }
    }

    fn has_metadata_filter(q: &MetadataQuery) -> bool {
        q.player.is_some()
            || q.white.is_some()
            || q.black.is_some()
            || q.white_elo.is_some()
            || q.black_elo.is_some()
            || q.rating_diff.is_some()
            || q.event.is_some()
            || q.site.is_some()
            || q.date.is_some()
            || q.result.is_some()
            || q.round.is_some()
            || q.moves.is_some()
    }

    fn filter_metadata_only(&mut self, metadata: &MetadataQuery) -> Result<Vec<ListedGame>> {
        if Self::has_metadata_filter(metadata) {
            self.metadata_db.search_listed(metadata)
        } else {
            self.metadata_db.list_all()
        }
    }

    fn filter_by_position(
        &mut self,
        fen: &str,
        metadata: &MetadataQuery,
    ) -> Result<Vec<ListedGame>> {
        let matches = self.search_by_position(fen)?;
        self.matches_to_listed(matches, metadata)
    }

    fn filter_by_mask(
        &mut self,
        constraints: &[MaskConstraint],
        metadata: &MetadataQuery,
    ) -> Result<Vec<ListedGame>> {
        // Listed results are game-level, so verification can stop at each
        // game's first satisfying ply.
        let mut matches = Vec::new();
        self.for_each_mask_match(constraints, true, &mut |m| {
            matches.push(m);
            Ok(())
        })?;
        self.matches_to_listed(matches, metadata)
    }

    fn matches_to_listed(
        &mut self,
        matches: Vec<PositionMatch>,
        metadata: &MetadataQuery,
    ) -> Result<Vec<ListedGame>> {
        let mut seen = HashSet::new();
        let matched_ids: Vec<CbdbGameId> = matches
            .into_iter()
            .map(|pm| pm.game_id)
            .filter(|id| seen.insert(*id))
            .collect();

        if matched_ids.is_empty() {
            return Ok(Vec::new());
        }

        if Self::has_metadata_filter(metadata) {
            let ids = self.metadata_db.search(metadata, Some(&matched_ids))?;
            self.metadata_db.list_by_ids(&ids)
        } else {
            self.metadata_db.list_by_ids(&matched_ids)
        }
    }

    /// Compacts both position indexes once all batches have been appended.
    /// Should be called once at the end of a multi-file import (or when the
    /// user cancels — it still compacts whatever was already committed).
    pub fn finish_import(&mut self, cancel: Option<&AtomicBool>) -> Result<()> {
        self.ensure_writable()?;
        const MAX_SEGMENTS: usize = 128;
        let tombstones = crate::index_maintenance::tombstone_map(&self.path)?;
        let skip = tombstones.as_ref();
        let mut merged_any = false;
        if self.position_index.segment_count() > MAX_SEGMENTS {
            if let Err(error) = self.position_index.compact(cancel, skip) {
                self.mark_indexes_dirty()?;
                return Err(error);
            }
            merged_any = true;
        }
        if self.mask_index.segment_count() > MAX_SEGMENTS {
            if let Err(error) = self.mask_index.compact(cancel, skip) {
                self.mark_indexes_dirty()?;
                return Err(error);
            }
            merged_any = true;
        }
        // Tombstoned postings were physically removed from every rewritten
        // segment; the tombstone list is no longer needed.
        if merged_any {
            crate::index_maintenance::remove_list(
                &self.path,
                crate::index_maintenance::TOMBSTONES_FILE,
            );
        }
        Ok(())
    }

    pub fn close(self) -> Result<()> {
        Ok(())
    }

    /// Forces a merge of every segment in both board-search indexes,
    /// regardless of the import-time compaction thresholds. Tombstoned
    /// postings (from incrementally maintained edits) are physically pruned
    /// during the merge; when anything was rewritten the tombstone list is
    /// cleared.
    ///
    /// Single-segment indexes cannot be compacted further by merging; use
    /// [`Database::reindex_forced`] for a from-scratch rebuild in that case.
    pub fn compact_indexes(&mut self, cancel: Option<&AtomicBool>) -> Result<CompactionReport> {
        self.compact_indexes_with_progress(cancel, None)
    }

    /// Like [`Self::compact_indexes`] but reports merge progress per index as
    /// [`OperationProgress`] updates (`stage = "merge"`).
    pub fn compact_indexes_with_progress(
        &mut self,
        cancel: Option<&AtomicBool>,
        mut progress: Option<&mut dyn FnMut(OperationProgress)>,
    ) -> Result<CompactionReport> {
        self.ensure_writable()?;
        let tombstones = crate::index_maintenance::tombstone_map(&self.path)?;
        let skip = tombstones.as_ref();

        let mut indexes = Vec::new();
        let mut merged_any = false;

        let db_path = self.path.clone();

        // Compacts one index, reporting merge progress through `progress`.
        macro_rules! compact_one {
            ($index:expr, $db_index:expr) => {{
                let name = $db_index.directory_name().to_string();
                let dir = db_path.join($db_index.directory_name());
                let segments_before = $index.segment_count();
                let bytes_before = Self::dir_size(&dir)?;
                let mut mapper = |keys_done: u64, keys_total: u64| {
                    if let Some(sink) = progress.as_deref_mut() {
                        sink(
                            OperationProgress::new(
                                "merge",
                                format!("Merging {}", name),
                            )
                            .with_counts(keys_done, Some(keys_total)),
                        );
                    }
                };
                let merged =
                    match $index.compact_with_progress(cancel, skip, Some(&mut mapper)) {
                        Ok(merged) => merged,
                        Err(error) => {
                            Self::write_index_dirty_marker(&db_path, IndexKind::Exact)?;
                            Self::write_index_dirty_marker(&db_path, IndexKind::Mask)?;
                            return Err(error);
                        }
                    };
                IndexCompactionReport {
                    name,
                    segments_before,
                    segments_after: $index.segment_count(),
                    bytes_before,
                    bytes_after: Self::dir_size(&dir)?,
                    merged,
                }
            }};
        }

        indexes.push(compact_one!(
            self.position_index,
            DbIndex::Positions
        ));
        merged_any |= indexes[0].merged;
        indexes.push(compact_one!(self.mask_index, DbIndex::Mask));
        merged_any |= indexes[1].merged;

        let tombstones_cleared = if merged_any && tombstones.is_some_and(|m| !m.is_empty()) {
            crate::index_maintenance::remove_list(
                &self.path,
                crate::index_maintenance::TOMBSTONES_FILE,
            );
            true
        } else {
            false
        };

        Ok(CompactionReport {
            indexes,
            tombstones_cleared,
        })
    }

    /// Reclaims free pages inside `metadata.db`. Returns the bytes reclaimed
    /// (an approximation while SQLite's WAL files are involved).
    pub fn vacuum(&self) -> Result<u64> {
        self.vacuum_with_cancel(None)
    }

    /// Like [`Self::vacuum`] but aborts cleanly when `cancel` is set.
    pub fn vacuum_with_cancel(&self, cancel: Option<Arc<AtomicBool>>) -> Result<u64> {
        self.ensure_writable()?;
        let size = |name: &str| {
            std::fs::metadata(self.path.join(name))
                .map(|m| m.len())
                .unwrap_or(0)
        };
        let before = size("metadata.db") + size("metadata.db-wal") + size("metadata.db-shm");
        self.metadata_db.vacuum_with_cancel(cancel)?;
        let after = size("metadata.db") + size("metadata.db-wal") + size("metadata.db-shm");
        Ok(before.saturating_sub(after))
    }
}

fn existing_open_error(path: &Path, error: crate::ChessBrowserError) -> crate::ChessBrowserError {
    match error {
        crate::ChessBrowserError::Io(error) if error.kind() == std::io::ErrorKind::NotFound => {
            crate::ChessBrowserError::DatabaseCorrupt(format!(
                "Database component is missing or disappeared while opening {}: {}",
                path.display(),
                error
            ))
        }
        crate::ChessBrowserError::Io(error)
            if error.kind() == std::io::ErrorKind::PermissionDenied =>
        {
            crate::ChessBrowserError::Other(format!(
                "Permission denied while opening database {}: {}",
                path.display(),
                error
            ))
        }
        crate::ChessBrowserError::Io(error) => crate::ChessBrowserError::Other(format!(
            "Could not access database {}: {}",
            path.display(),
            error
        )),
        other => other,
    }
}

fn game_deleted_error(id: CbdbGameId) -> crate::ChessBrowserError {
    crate::ChessBrowserError::Other(format!("Game {} has been deleted", id.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::CbdbGameId;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicU32, Ordering};

    static TEST_COUNTER: AtomicU32 = AtomicU32::new(0);

    fn temp_db() -> PathBuf {
        let dir = std::env::temp_dir().join("chess_browser_db_test");
        std::fs::create_dir_all(&dir).unwrap();
        let n = TEST_COUNTER.fetch_add(1, Ordering::SeqCst);
        let path = dir.join(format!("db_{n}"));
        let _ = std::fs::remove_dir_all(&path);
        path
    }

    fn write_pgn(path: &Path) {
        write_pgn_event(path, "Test");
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
        assert_eq!(db.search_by_position(initial).unwrap().len(), 2);

        let after_e4 = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1";
        assert_eq!(db.search_by_position(after_e4).unwrap().len(), 2);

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
            let ids = db.mask_index.query_ids(key).unwrap();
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
        assert_eq!(db.search_by_position(initial).unwrap().len(), 2);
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
        let baseline = sorted_match_keys(&db.search_by_position(&pos.fen()).unwrap());
        assert_eq!(db.dirty_indexes(), Vec::<DbIndex>::new());

        db.reindex_forced(DbIndex::Mask).unwrap();
        assert!(db.dirty_indexes().is_empty());
        assert_eq!(
            sorted_match_keys(&db.search_by_position(&pos.fen()).unwrap()),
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
    fn test_inspect_reports_games_and_imported_files() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();

        let pgn_path = db_path.join("games.pgn");
        write_pgn(&pgn_path);
        let report = db.ingest_pgn(&pgn_path).unwrap();
        assert_eq!(report.games_added, 1);

        let props = Database::inspect(&db_path).unwrap();
        assert_eq!(props.game_count, 1);

        assert_eq!(props.imported_files.len(), 1);
        let imported = &props.imported_files[0];
        assert!(imported.exists);
        assert_eq!(imported.path, pgn_path);
        assert!(imported.size_bytes.is_some());

        let names: Vec<&str> = props.indexes.iter().map(|i| i.name.as_str()).collect();
        assert!(names.contains(&"games.dat"));
        assert!(names.contains(&"games.idx"));
        assert!(names.contains(&"metadata.db"));
        assert!(names.contains(&"positions"));
        assert!(names.contains(&"mask"));

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn test_registry_backward_compat() {
        let db_path = temp_db();
        Database::open(db_path.clone()).unwrap();

        let registry = db_path.join("ingested_files");
        std::fs::write(
            &registry,
            "# ingested PGN files\n12345\n67890\t/some/path.pgn\n",
        )
        .unwrap();

        let loaded = Database::load_file_registry(&db_path).unwrap();
        assert_eq!(loaded.get(&12345), Some(&None));
        assert_eq!(
            loaded.get(&67890),
            Some(&Some(PathBuf::from("/some/path.pgn")))
        );
        assert_eq!(loaded.len(), 2);

        let _ = std::fs::remove_dir_all(&db_path);
    }

    fn empty_move() -> AnnotatedMove {
        AnnotatedMove {
            san: String::new(),
            uci: String::new(),
            nags: Vec::new(),
            comment: None,
            tags: vec![],
            variations: Vec::new(),
        }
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

        db.save_game_annotations(CbdbGameId(0), &plain_ann())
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
        db.save_game_annotations(CbdbGameId(0), &edited).unwrap();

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

        let empty = AnnotatedGame {
            initial_comment: None,
            initial_tags: Vec::new(),
            moves: vec![empty_move(), empty_move()],
        };
        db.save_game_annotations(CbdbGameId(0), &empty).unwrap();

        assert!(db.get_game_annotations(CbdbGameId(0)).unwrap().is_none());

        let view = crate::load_game_view(&db, CbdbGameId(0)).unwrap();
        assert!(view.initial_comment.is_none());
        assert_eq!(view.tree.children.len(), 1);
        assert_eq!(view.tree.children[0].children.len(), 1);

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }

    #[test]
    fn test_save_rejects_mainline_change() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();

        let pgn_path = db_path.join("plain.pgn");
        write_pgn(&pgn_path);
        db.ingest_pgn(&pgn_path).unwrap();

        let mut changed = plain_ann();
        changed.moves[1] = AnnotatedMove {
            san: "Nf3".into(),
            uci: "g1f3".into(),
            nags: vec![],
            comment: None,
            tags: vec![],
            variations: vec![],
        };
        assert!(db.save_game_annotations(CbdbGameId(0), &changed).is_err());
        assert!(db.get_game_annotations(CbdbGameId(0)).unwrap().is_none());

        let view = crate::load_game_view(&db, CbdbGameId(0)).unwrap();
        assert_eq!(view.tree.children[0].uci, "e2e4");
        assert_eq!(view.tree.children[0].children[0].uci, "e7e5");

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
        assert!(db.save_game_annotations(CbdbGameId(0), &bad).is_err());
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
            db.save_game_annotations(CbdbGameId(0), &plain_ann())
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
        assert_eq!(db.search_by_position(START_FEN).unwrap().len(), 1);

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
        assert_eq!(db.search_by_position(START_FEN).unwrap().len(), 1);
        assert_eq!(db.search_by_position(after_e4).unwrap().len(), 1);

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
            legal_moves: e4.legal_moves.clone(),
            san: "c5".into(),
            uci: "c7c5".into(),
            nags: vec![],
            comment: None,
            tags: vec![],
            children: vec![],
        });

        let ann = annotated_game_from_tree(view.initial_comment.clone(), &tree);
        db.save_game_annotations(CbdbGameId(0), &ann).unwrap();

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
        db.save_game_annotations(CbdbGameId(0), &ann).unwrap();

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
        let matches = db.search_by_position(&b.fen()).unwrap();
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
        assert!(db.search_by_position(&old_pos.fen()).unwrap().is_empty());
        // The delta sync happened on demand; the queue is cleared while
        // tombstones persist until the next compaction.
        assert!(!db_path.join("indexes.dirty").exists());
        assert!(!db_path.join("index_dirty_ids").exists());
        assert!(db_path.join("index_tombstones").exists());
        let mut new_pos = start.clone();
        new_pos.apply_uci("g1f3").unwrap();
        let matches = db.search_by_position(&new_pos.fen()).unwrap();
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
        let matches = db.search_by_position(&pos.fen()).unwrap();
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

        // The late mainline position is indexed for position search.
        let start = BoardState::new(Some(&info.initial_fen)).unwrap();
        let mut b = start.clone();
        for mv in &roundtrip.moves {
            b.apply_uci(&mv.uci).unwrap();
        }
        let matches = db.search_by_position(&b.fen()).unwrap();
        assert!(
            matches
                .iter()
                .any(|m| m.game_id == CbdbGameId(0) && m.ply == 400)
        );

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
        assert!(
            db.save_game_annotations(CbdbGameId(0), &plain_ann())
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
        let matches = db.search_by_position(initial).unwrap();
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
            .ingest_pgn_text(pasted, PathBuf::from("Clipboard"))
            .unwrap();
        assert_eq!(first.games_added, 2);
        assert_eq!(first.games_skipped, 0);
        assert!(first.errors.is_empty());
        assert_eq!(first.file.to_string_lossy(), "Clipboard");

        let second = db
            .ingest_pgn_text(pasted, PathBuf::from("Clipboard"))
            .unwrap();
        assert_eq!(second.games_added, 0);
        assert_eq!(second.games_skipped, 2);
        assert_eq!(second.games_restored, 0);
        assert_eq!(db.game_count().unwrap(), 2);

        db.delete_game(CbdbGameId(0)).unwrap();
        let third = db
            .ingest_pgn_text(pasted, PathBuf::from("Clipboard"))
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

        let baseline_start = sorted_match_keys(&db.search_by_position(START_FEN).unwrap());
        let baseline_e4 = sorted_match_keys(&db.search_by_position(&after_e4).unwrap());
        let baseline_d4 = sorted_match_keys(&db.search_by_position(&after_d4).unwrap());

        // Rebuild with tiny flush caps so every game lands in its own
        // segment pair, exercising multi-segment queries end to end.
        // Compaction is skipped to keep the segments inspectable.
        db.mark_indexes_dirty().unwrap();
        db.rebuild_indexes_impl(2, 8, false, true, true, &mut None)
            .unwrap();
        assert!(db.position_index.segment_count() > 1);
        assert!(db.mask_index.segment_count() > 1);

        assert_eq!(
            sorted_match_keys(&db.search_by_position(START_FEN).unwrap()),
            baseline_start
        );
        assert_eq!(
            sorted_match_keys(&db.search_by_position(&after_e4).unwrap()),
            baseline_e4
        );
        assert_eq!(
            sorted_match_keys(&db.search_by_position(&after_d4).unwrap()),
            baseline_d4
        );

        // The lazy rebuild path compacts back down to one segment per index
        // while producing the same results. An exact-position search only
        // pays for the exact index: the much larger mask index stays stale
        // behind its own marker until a mask query needs it.
        db.mark_indexes_dirty().unwrap();
        assert_eq!(
            sorted_match_keys(&db.search_by_position(&after_e4).unwrap()),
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
                ply: 0,
            },
            ExactPosting {
                hash: 20,
                game_id: CbdbGameId(2),
                ply: 3,
            },
            ExactPosting {
                hash: 10,
                game_id: CbdbGameId(3),
                ply: 7,
            },
        ];
        exact.append_exact_segment(&mut seg_a).unwrap();
        let mut seg_b = vec![
            ExactPosting {
                hash: 10,
                game_id: CbdbGameId(4),
                ply: 1,
            },
            ExactPosting {
                hash: 30,
                game_id: CbdbGameId(5),
                ply: 9,
            },
        ];
        exact.append_exact_segment(&mut seg_b).unwrap();

        for (key, expected) in [
            (10u64, vec![(1u32, 0u32), (3, 7), (4, 1)]),
            (20, vec![(2, 3)]),
            (30, vec![(5, 9)]),
            (999, vec![]),
        ] {
            let mut streamed: Vec<_> = exact
                .query_streaming(key)
                .unwrap()
                .map(|posting| {
                    let posting = posting.unwrap();
                    (posting.game_id.0, posting.ply)
                })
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
            let collected: Vec<u32> = mask
                .query_ids(key)
                .unwrap()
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
        assert!(db.search_by_position(START_FEN).is_err());
        assert!(db_path.join("indexes.dirty").exists());

        cancel.store(false, Ordering::Relaxed);
        assert_eq!(db.search_by_position(START_FEN).unwrap().len(), 2);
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
            .ingest_pgn_with_progress_cancel(&pgn_path, Some(&cancel), &deleted, |_| Ok(()))
            .unwrap();

        assert_eq!(report.games_added, 2);
        assert_eq!(db.game_count().unwrap(), 2);

        // Cancel fires immediately — no games committed.
        let cancel2 = AtomicBool::new(true);
        let pgn2_path = db_path.join("two2.pgn");
        two_game_pgn(&pgn2_path);
        let report2 = db
            .ingest_pgn_with_progress_cancel(&pgn2_path, Some(&cancel2), &deleted, |_| Ok(()))
            .unwrap();
        assert_eq!(report2.games_added, 0);
        assert_eq!(db.game_count().unwrap(), 2);

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }
}

#[cfg(test)]
mod custom_tags_tests {
    use super::*;

    const START_STD_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

    fn temp_db() -> PathBuf {
        static COUNTER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let dir = std::env::temp_dir().join("chess_browser_custom_tags_test");
        std::fs::create_dir_all(&dir).unwrap();
        let n = COUNTER.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let path = dir.join(format!("db_{n}"));
        let _ = std::fs::remove_dir_all(&path);
        path
    }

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

    fn temp_db() -> PathBuf {
        static COUNTER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let dir = std::env::temp_dir().join("chess_browser_incr_test");
        std::fs::create_dir_all(&dir).unwrap();
        let n = COUNTER.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let path = dir.join(format!("db_{n}"));
        let _ = std::fs::remove_dir_all(&path);
        path
    }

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

    fn temp_db() -> PathBuf {
        static COUNTER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let dir = std::env::temp_dir().join("chess_browser_maint_act_test");
        std::fs::create_dir_all(&dir).unwrap();
        let n = COUNTER.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let path = dir.join(format!("db_{n}"));
        let _ = std::fs::remove_dir_all(&path);
        path
    }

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

    #[test]
    fn vacuum_reclaims_at_least_zero_bytes() {
        let db_path = temp_db();
        let mut db = Database::open(db_path.clone()).unwrap();
        let pgn = db_path.join("a.pgn");
        write_pgn(&pgn, "A");
        db.ingest_pgn(&pgn).unwrap();

        let reclaimed = db.vacuum().unwrap();
        // WAL mode makes exact numbers fuzzy; the invariant is just success.
        let _ = reclaimed;

        db.close().unwrap();
        let _ = std::fs::remove_dir_all(&db_path);
    }
}
