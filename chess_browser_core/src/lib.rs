pub mod annotation;
pub mod any_db;
pub mod chessbase;
pub mod config;
pub mod crosstable;
pub mod database;
pub mod db_traits;
pub mod error;
pub mod filesystem;
pub mod game_analysis;
pub mod game_view;
pub mod import_pipeline;
pub mod maintenance;
pub mod migration;
pub mod openings;
pub mod paste;
pub mod pgn_db;
pub mod paths;
pub mod see;
pub mod tracker;
pub mod types;
pub mod uci;
pub mod verify;

pub(crate) mod board;
pub(crate) mod facts;
pub(crate) mod filter_tree;
pub(crate) mod format;
pub(crate) mod games_checkpoint;
pub(crate) mod index_maintenance;
pub(crate) mod journal;
pub(crate) mod lock;
pub(crate) mod metadata_codec;
pub(crate) mod metadata_db;
pub(crate) mod metadata_rebuild;
pub(crate) mod move_code;
pub(crate) mod pgn;
pub(crate) mod pgn_filter;
pub(crate) mod pgn_writer;
pub(crate) mod position_index;
pub(crate) mod storage;
#[cfg(test)]
pub(crate) mod testutil;

pub use annotation::{
    AnnotatedGame, AnnotatedMove, CommentTag, MAX_VARIATION_DEPTH, TRANSPORT_DEPTH_LIMIT,
    normalize_nags,
};
pub use board::{BoardState, MoveIntel, MoveResult, PositionInfo, ReplyMoves};
pub use database::{
    BookIndexState, BookIndexStatus, BookMoveStats, BookPositionStats, BulkImport,
    CompactionReport, Database, DatabaseStatus, DbIndex, ImportedFileInfo, IndexCompactionReport,
    IndexInfo, IndexStatus, RebuildObserver, RebuildProgress, ScopeRegistration,
    SourceLedgerEntry, SourcePresence, is_database_dir,
};
pub use error::{ChessBrowserError, Result};
pub use filesystem::{
    DirectoryEntry, DirectoryEntryKind, chessbase_companion_files, chessbase_total_size,
    list_directory,
};
pub use format::CURRENT_VERSION;

/// Coarse progress report emitted by long-running maintenance operations
/// (compaction, verification, migration). Observers receive these between
/// work units; they must be cheap, as they run on the worker thread.
#[derive(Debug, Clone)]
pub struct OperationProgress {
    /// Machine-readable stage label, e.g. `"merge"`, `"records"`, `"segments"`.
    pub stage: String,
    /// Human-readable description suitable for direct display.
    pub message: String,
    pub current: u64,
    /// `None` when the operation cannot know its total upfront.
    pub total: Option<u64>,
}

impl OperationProgress {
    pub fn new(stage: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            stage: stage.into(),
            message: message.into(),
            current: 0,
            total: None,
        }
    }

    pub fn with_counts(mut self, current: u64, total: Option<u64>) -> Self {
        self.current = current;
        self.total = total;
        self
    }
}
pub use game_view::{
    GameTagsDto, GameTreeNode, GameViewData, annotated_game_from_tree,
    annotated_game_from_tree_with_initial_tags, build_game_view, load_game_view,
    validate_annotated_move, validate_annotated_sequence,
};
pub use maintenance::{
    DeepChecks, FilterCoverage, GamesFileStats, MaintenanceReport, PendingJournal,
    QuickIntegrity, StorageEntry, maintenance_deep_checks, maintenance_report,
    maintenance_report_quick,
};
pub use migration::{
    MigrationOutcome, MigrationPlan, MigrationReport, detect_format_version,
    dry_run as migrate_dry_run, migrate as migrate_database,
    migrate_with_observer as migrate_database_with_observer,
};
pub use paste::{
    ParsedPgnGame, PasteMode, PasteOutcome, PasteRequest, apply_paste, parse_pgn_text,
    pgn_identity_hashes, serialize_buffer_to_pgn,
};
pub use database::{GameSelector, SelectionFilter, SelectionStats};
pub use import_pipeline::{phase_percent, transfer_units};
pub use pgn::{
    count_game_sections_reader, count_games, hash_and_count_reader, hash_bytes,
    pgn_file_identity_hashes,
};
pub use storage::{CBDB_SOURCE_DIGEST_SEED, identity_hashes_for_ids, source_digest_from_path};
pub use pgn_db::{
    GameEdit, PgnDatabase, PgnGame, PgnGameIndex, PgnGameInfo, PgnListedGame, PgnTextStatus,
};
pub use types::{
    BoardFilter, CbdbGameId, CbhGameId, CbhListedGame, CbdbListedGame, Color, DeferIndexes,
    EventEntry, ExternalGame, FilterSpec, GameDate, GameId, GameInfo, GameMeta, GameResult,
    GameTags, ImportPhase, ImportProgress, IngestOptions, IngestReport, JsonScalar, ListParams,
    ListedGame, MaskConstraint, MetadataQuery, PieceType, PlayerEntry, PlayerFilter, PositionMatch,
    RangeFilter, Square, TimeControl, Variant, parse_square, piece_square_key, square_name,
};
pub use tracker::{
    Association, BroadcastRoundSummary, BroadcastSummary, Clock, ExtraKind, ExtraOption,
    FetchResult, FilterSupport, GameFilters, GameProvider, HttpTransport, Provider,
    ProviderCapabilities, RUN_LEASE_TTL_SECS, ResourceType, RunContext, RunLimits, RunOutcome,
    SystemClock, TopBroadcastsPage, Tracker, TrackerId, TrackerProgress, TrackerRunReport,
    TrackerSpec, TrackerStore, TrackerWithAssociations, list_broadcasts, list_top_broadcasts,
    normalize_broadcast_id, provider_for, purge_tracker_from_databases, run_due_for_database,
    run_tracker, validate_filters,
};
#[cfg(feature = "providers")]
pub use tracker::UreqTransport;
pub use any_db::AnyDatabase;
pub use db_traits::{
    CbhQueryable, DbKind, GameSource, ImportTarget, Maintainable, MetadataQueryable, MutableGameStore,
    PgnQueryable, PositionQueryable,
};
pub use verify::{
    FileReport, VerificationReport, VerifyDepth, verify as verify_database,
    verify_with as verify_database_with, verify_with_observer as verify_database_with_observer,
};
pub use chessbase::{ChessbaseDb, ChessbaseFormat, detect_format as detect_chessbase_format, is_chessbase_path};
