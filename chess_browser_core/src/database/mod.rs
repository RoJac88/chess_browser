//! CBDB container: the [`Database`] coordinator and its lifecycle.
//!
//! The concern-specific `impl Database` blocks live in the sibling modules:
//! [`ingest`] (PGN import), [`edit`] (game editing/deletion), [`search`]
//! (position/mask queries and listings), [`book`] (opening-book
//! statistics), [`rebuild`] (index maintenance) and [`status`] (inspection
//! reports, compaction, vacuum).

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
    /// Per-database zstd level imports use when no explicit per-import
    /// override is given: the stored default if valid, else the built-in
    /// default.
    pub compression_level_default: i32,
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
    /// Key filters (`seg_NNNNN.flt`) regenerated for segments that had none.
    /// Missing filters are permissive but slow queries down.
    pub filters_backfilled: usize,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ImportedFileInfo {
    /// xxh3-64 of the source file's bytes at import time (registry key).
    pub file_hash: u64,
    pub path: PathBuf,
    /// `Some` when the path was stat'd; `None` when the caller asked for a
    /// stat-free snapshot — statting registry paths can block for a long
    /// time on slow/unmounted mounts, so interactive callers skip it.
    pub exists: Option<bool>,
    pub size_bytes: Option<u64>,
    /// Ledger-derived presence of the games this file contributed, computed
    /// entirely from `metadata.db` (no source-file access). `None` when the
    /// file is untracked.
    pub presence: Option<SourcePresence>,
}

/// Per-file game presence from the attribution ledger (metadata schema
/// v2): how many games a registered source contributed and how many are
/// still in the database.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct SourcePresence {
    /// Ledger count of games this file hash contributed. `None` when the
    /// file is untracked (registered by an older build, or never imported
    /// with attribution) — presence cannot be reported without it.
    pub expected: Option<u64>,
    /// Contributed games that are live (not soft-deleted).
    pub live: u64,
    /// Contributed games that are soft-deleted; reimporting the source
    /// restores them.
    pub restorable: u64,
    /// Contributed games with no rows left (purged) or whose identity was
    /// edited away; reimporting the source adds the original back.
    pub missing: u64,
}

impl SourcePresence {
    /// True when every game the file contributed is still live.
    pub fn is_complete(&self) -> bool {
        self.restorable == 0 && self.missing == 0
    }
}

/// Cheap per-file metadata recorded in the ingested-files registry so
/// "modified since import" checks need one stat instead of re-reading the
/// whole source file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct RegistryMeta {
    pub size: u64,
    pub mtime: Option<i64>,
}

/// The parsed ingested-files registry: file-hash → source path plus the
/// optional size/mtime metadata (absent for pre-v2 registry lines).
pub(crate) struct FileRegistry {
    pub files: HashMap<u64, Option<PathBuf>>,
    pub meta: HashMap<u64, RegistryMeta>,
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
    registry_meta: HashMap<u64, RegistryMeta>,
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
        let registry = Self::load_file_registry(&path)?;
        Ok(Self {
            path,
            lock,
            storage,
            position_index,
            mask_index,
            metadata_db,
            ingested_files: registry.files,
            registry_meta: registry.meta,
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
    /// Opens an existing database for writing, creating it first when the
    /// directory does not exist yet. Callers wanting a friendly error for a
    /// missing *parent* directory should check that before calling.
    pub fn open_or_create(path: PathBuf) -> Result<Self> {
        if path.exists() {
            Self::open_writer(path)
        } else {
            Self::create(path)
        }
    }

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
                crate::ChessBrowserError::DatabaseMissing(path.display().to_string())
            } else {
                crate::ChessBrowserError::DatabaseAccess(format!(
                    "{}: {}",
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
                    return Err(crate::ChessBrowserError::DatabaseAccess(format!(
                        "component {}: {}",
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
        let registry = Self::load_file_registry(&path)?;
        let database = Self {
            path,
            lock,
            storage,
            position_index,
            mask_index,
            metadata_db,
            ingested_files: registry.files,
            registry_meta: registry.meta,
            hash_to_ids: None,
            rebuild_observer: None,
            rebuild_cancel: None,
        };
        if database.position_index.was_repaired() {
            database.mark_index_dirty(IndexKind::Exact)?;
        }
        if database.mask_index.was_repaired() {
            database.mark_index_dirty(IndexKind::Mask)?;
        }
        Ok(database)
    }

    fn registry_path(db_path: &Path) -> PathBuf {
        db_path.join("ingested_files")
    }

    pub(crate) fn load_file_registry(db_path: &Path) -> Result<FileRegistry> {
        let registry_path = Self::registry_path(db_path);
        let mut registry = FileRegistry {
            files: HashMap::new(),
            meta: HashMap::new(),
        };

        if !registry_path.exists() {
            return Ok(registry);
        }

        let file = File::open(&registry_path)?;
        let reader = BufReader::new(file);

        for line in reader.lines() {
            let line = line?;
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            // v2 lines: `hash\tpath\tsize\tmtime`; v1 lines (`hash`,
            // `hash\tpath`) carry no metadata and stay loadable.
            let mut parts = trimmed.split('\t');
            let hash = parts.next().and_then(|h| h.trim().parse::<u64>().ok());
            let path = parts.next().map(|p| PathBuf::from(p.trim()));
            let size = parts.next().and_then(|s| s.trim().parse::<u64>().ok());
            let mtime = parts.next().and_then(|m| m.trim().parse::<i64>().ok());
            if let Some(hash) = hash {
                if let (Some(size), mtime) = (size, mtime) {
                    registry.meta.insert(hash, RegistryMeta { size, mtime });
                }
                registry.files.insert(hash, path);
            }
        }

        Ok(registry)
    }

    fn register_file(&mut self, file_hash: u64, path: &Path) -> Result<()> {
        self.ingested_files
            .insert(file_hash, Some(path.to_path_buf()));
        // Best-effort stat: records size/mtime so later "modified since
        // import" checks never need to re-read the file.
        if let Some(meta) = Self::stat_source(path) {
            self.registry_meta.insert(file_hash, meta);
        } else {
            self.registry_meta.remove(&file_hash);
        }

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
            match path {
                Some(path) => match self.registry_meta.get(&hash) {
                    Some(meta) => content.push_str(&format!(
                        "{hash}\t{}\t{}\t{}\n",
                        path.display(),
                        meta.size,
                        meta.mtime.map_or(String::new(), |m| m.to_string())
                    )),
                    None => content.push_str(&format!("{hash}\t{}\n", path.display())),
                },
                None => content.push_str(&format!("{hash}\n")),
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

    /// Stats a source path for registry metadata; `None` when it is not a
    /// regular file (or cannot be stat'd).
    pub(crate) fn stat_source(path: &Path) -> Option<RegistryMeta> {
        let meta = std::fs::metadata(path).ok()?;
        if !meta.is_file() {
            return None;
        }
        Some(RegistryMeta {
            size: meta.len(),
            mtime: meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs() as i64),
        })
    }

    fn ensure_hash_to_ids(&mut self) -> Result<&HashMap<u64, Vec<CbdbGameId>>> {
        if self.hash_to_ids.is_none() {
            self.hash_to_ids = Some(self.storage.read_hash_ids()?);
        }
        Ok(self.hash_to_ids.as_ref().unwrap())
    }

    /// Dedup check backed solely by `hash_to_ids`. `Storage::has_game` is
    /// retained only for storage-level tests; imports use this.
    pub(crate) fn has_game(&mut self, game_hash: u64) -> Result<bool> {
        Ok(self.ensure_hash_to_ids()?.contains_key(&game_hash))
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

    /// The per-database zstd level stored for imports, or `None` when the
    /// database has no stored default (imports then use the built-in
    /// default). Values outside 1..=22 are treated as unset.
    pub fn compression_level_default(&self) -> Result<Option<i32>> {
        Ok(self
            .metadata_db
            .db_setting(crate::metadata_db::DB_SETTING_COMPRESSION_LEVEL)?
            .and_then(|value| value.parse::<i32>().ok())
            .filter(|level| (1..=22).contains(level)))
    }

    /// The zstd level imports into this database use when no explicit
    /// per-import override is given: the stored default if valid, else the
    /// built-in default.
    pub(crate) fn effective_compression_level(&self) -> Result<i32> {
        Ok(self
            .compression_level_default()?
            .unwrap_or(crate::storage::DEFAULT_ZSTD_LEVEL))
    }

    /// Stores (`Some`) or clears (`None`) the per-database compression level
    /// imports use when no explicit per-import override is given. `None`
    /// restores the built-in default.
    pub fn set_compression_level_default(&mut self, level: Option<i32>) -> Result<()> {
        self.ensure_writable()?;
        if let Some(level) = level
            && !(1..=22).contains(&level)
        {
            return Err(crate::ChessBrowserError::Other(format!(
                "compression level {level} is out of range 1..=22"
            )));
        }
        self.metadata_db.set_db_setting(
            crate::metadata_db::DB_SETTING_COMPRESSION_LEVEL,
            level.map(|level| level.to_string()).as_deref(),
        )?;
        Ok(())
    }

    pub fn close(self) -> Result<()> {
        Ok(())
    }

}

mod book;
mod edit;
mod ingest;
mod rebuild;
mod search;
pub mod selection;
pub use book::{BookIndexState, BookIndexStatus, BookMoveStats, BookPositionStats};
pub use selection::{GameSelector, SelectionFilter, SelectionStats};
mod status;

#[cfg(test)]
mod testing;

/// True when `path` is a directory holding a CBDB container's core file pair
/// (`games.dat` + `games.idx`). This is the filesystem-level probe used to
/// tell database directories apart from plain folders in directory listings;
/// it does not validate file contents.
pub fn is_database_dir(path: &Path) -> bool {
    path.is_dir() && has_database_files(path)
}

/// True when `path` holds the CBDB core file pair. For entries already known
/// to be directories this skips the redundant `is_dir` stat of
/// [`is_database_dir`] — one network round-trip less per entry on mounts.
pub(crate) fn has_database_files(path: &Path) -> bool {
    path.join("games.idx").exists() && path.join("games.dat").exists()
}

pub(crate) fn existing_open_error(path: &Path, error: crate::ChessBrowserError) -> crate::ChessBrowserError {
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
            crate::ChessBrowserError::DatabaseAccess(format!(
                "{}: permission denied ({error})",
                path.display(),
            ))
        }
        crate::ChessBrowserError::Io(error) => crate::ChessBrowserError::DatabaseAccess(
            format!("{}: {error}", path.display()),
        ),
        other => other,
    }
}

pub(crate) fn game_deleted_error(id: CbdbGameId) -> crate::ChessBrowserError {
    crate::ChessBrowserError::Other(format!("Game {} has been deleted", id.0))
}

// ---------------------------------------------------------------------------
// Capability traits — strict `GameId` delegates (no logic relocation).
// The concrete methods stay in `search.rs` / `edit.rs`; these impls are thin
// adaptors so generic callers can bound on `GameSource` etc.

impl crate::db_traits::sealed::Sealed for Database {}

impl crate::db_traits::GameSource for Database {
    type Id = CbdbGameId;

    fn game_count(&self) -> crate::Result<u64> {
        Ok(u64::from(self.storage.game_count()?))
    }

    fn load_game_view(&self, id: Self::Id) -> crate::Result<crate::GameViewData> {
        crate::game_view::load_game_view(self, id)
    }
}

impl crate::db_traits::MetadataQueryable for Database {
    fn page_games(
        &self,
        query: &MetadataQuery,
        params: ListParams<'_>,
    ) -> crate::Result<(u64, Vec<ListedGame>)> {
        self.list_games_page(query, params)
    }

    fn list_players(&self) -> crate::Result<Vec<PlayerEntry>> {
        self.list_players()
    }

    fn list_events(&self) -> crate::Result<Vec<EventEntry>> {
        self.list_events()
    }
}

impl crate::db_traits::PositionQueryable for Database {
    fn position_candidate_ids(
        &mut self,
        board: &BoardFilter,
        metadata: &MetadataQuery,
    ) -> crate::Result<Vec<Self::Id>> {
        self.position_candidate_ids(board, metadata)
    }

    fn search_position_ids(&mut self, fen: &str) -> crate::Result<Vec<Self::Id>> {
        self.search_position_ids(fen)
    }

    fn search_by_mask(
        &mut self,
        constraints: &[MaskConstraint],
    ) -> crate::Result<Vec<crate::types::PositionMatch>> {
        self.search_by_mask(constraints)
    }
}

impl crate::db_traits::MutableGameStore for Database {
    const SUPPORTS_SOFT_DELETE: bool = true;

    fn save_game(
        &mut self,
        id: Self::Id,
        edit: &crate::pgn_db::GameEdit,
    ) -> crate::Result<()> {
        // `Database::save_game` takes split tags + annotations; `GameEdit`
        // is the PGN-shaped payload. Map it to the CBDB signature.
        self.save_game(
            id,
            &edit.tags,
            &edit.raw_tags,
            &edit.annotations,
        )
    }

    fn create_game(
        &mut self,
        initial_fen: &str,
        tags: &GameTags,
        annotations: &crate::AnnotatedGame,
    ) -> crate::Result<Self::Id> {
        Ok(CbdbGameId(self.create_game(initial_fen, tags, &[], annotations)?))
    }

    fn delete_games(&mut self, ids: &[Self::Id]) -> crate::Result<u32> {
        // Call inherent `Database::delete_games(&self, _)` (takes `&self`) to
        // avoid recursing into this trait method (which takes `&mut self`).
        let me: &Database = &*self;
        me.delete_games(ids)
    }
}

impl crate::db_traits::ImportTarget for Database {
    fn ingest_pgn_file(
        &mut self,
        _path: &std::path::Path,
        _opts: crate::types::IngestOptions,
    ) -> crate::Result<crate::types::IngestReport> {
        // Import is async/batched via `import_pipeline.rs`; this sync stub
        // exists only so `ImportTarget` bounds compile. Callers use the
        // pipeline directly.
        Err(crate::ChessBrowserError::Other(
            "Use import_pipeline for CBDB ingest".into(),
        ))
    }
}

impl crate::db_traits::Maintainable for Database {
    fn rebuild_indexes(&mut self) -> crate::Result<()> {
        self.rebuild_indexes()
    }
}

#[cfg(test)]
mod dir_probe_tests {
    use super::*;

    fn temp_root(tag: &str) -> PathBuf {
        let suffix = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("cbdb-probe-{tag}-{suffix}"));
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    #[test]
    fn is_database_dir_requires_the_dat_idx_pair() {
        let root = temp_root("pair");
        let db = root.join("db");
        assert!(!is_database_dir(&db), "missing directory");
        std::fs::create_dir_all(&db).unwrap();
        assert!(!is_database_dir(&db), "empty directory");

        std::fs::write(db.join("games.dat"), b"x").unwrap();
        assert!(!is_database_dir(&db), "games.dat alone is not a database");

        std::fs::write(db.join("games.idx"), b"x").unwrap();
        assert!(is_database_dir(&db));

        // A plain file with the same contents is not a database directory.
        let file = root.join("not-a-db");
        std::fs::write(&file, b"x").unwrap();
        assert!(!is_database_dir(&file));
        assert!(!is_database_dir(&root.join("missing")));

        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn created_databases_are_recognized_as_database_dirs() {
        let root = temp_root("created");
        let db = root.join("real.cbdb");
        Database::create(db.clone()).unwrap();
        assert!(is_database_dir(&db));
        std::fs::remove_dir_all(root).unwrap();
    }
}
