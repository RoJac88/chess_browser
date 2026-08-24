pub mod annotation;
pub mod database;
pub mod error;
pub mod game_view;
pub mod maintenance;
pub mod migration;
pub mod paste;
pub mod pgn_db;
pub mod types;
pub mod verify;

pub(crate) mod board;
pub(crate) mod format;
pub(crate) mod index_maintenance;
pub(crate) mod journal;
pub(crate) mod lock;
pub(crate) mod metadata_db;
pub(crate) mod pgn;
pub(crate) mod pgn_writer;
pub(crate) mod position_index;
pub(crate) mod storage;

pub use annotation::{
    AnnotatedGame, AnnotatedMove, CommentTag, MAX_VARIATION_DEPTH, TRANSPORT_DEPTH_LIMIT,
    nag_symbol, normalize_nags,
};
pub use board::{BoardState, MoveResult};
pub use database::{
    CompactionReport, Database, DatabaseProperties, DatabaseStatus, DbIndex, ImportedFileInfo,
    IndexCompactionReport, IndexInfo, IndexStatus, RebuildObserver, RebuildProgress,
};
pub use error::{ChessBrowserError, Result};
pub use format::CURRENT_VERSION;
pub use game_view::{
    GameTagsDto, GameTreeNode, GameViewData, annotated_game_from_tree,
    annotated_game_from_tree_with_initial_tags, build_game_view, load_game_view,
    validate_annotated_move, validate_annotated_sequence,
};
pub use maintenance::{
    CompressionStats, FilterCoverage, MaintenanceReport, PendingJournal, QuickIntegrity,
    StorageEntry, maintenance_report,
};
pub use migration::{
    MigrationOutcome, MigrationPlan, MigrationReport, detect_format_version,
    dry_run as migrate_dry_run, migrate as migrate_database,
};
pub use paste::{
    ParsedPgnGame, PasteMode, PasteOutcome, PasteRequest, apply_paste, parse_pgn_text,
    pgn_identity_hashes, serialize_buffer_to_pgn,
};
pub use pgn::{count_games, estimate_game_count};
pub use pgn_db::{GameEdit, PgnDatabase, PgnGame, PgnGameIndex, PgnGameInfo, PgnListedGame};
pub use types::{
    BoardFilter, CbdbGameId, Color, EventEntry, FilterSpec, GameDate, GameInfo, GameResult,
    GameTags, ImportPhase, ImportProgress, IngestReport, ListedGame, MaskConstraint, MetadataQuery,
    PieceType, PlayerEntry, PlayerFilter, PositionMatch, RangeFilter, Square, parse_square,
    piece_square_key, square_name,
};
pub use verify::{
    FileReport, VerificationReport, VerifyDepth, verify as verify_database,
    verify_with as verify_database_with,
};
