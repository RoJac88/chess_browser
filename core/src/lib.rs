pub mod annotation;
pub mod database;
pub mod error;
pub mod game_view;
pub mod paste;
pub mod pgn_db;
pub mod types;

pub(crate) mod board;
pub(crate) mod format;
pub(crate) mod metadata_db;
pub(crate) mod pgn;
pub(crate) mod pgn_writer;
pub(crate) mod position_index;
pub(crate) mod storage;

pub use annotation::{
    AnnotatedGame, AnnotatedMove, MAX_VARIATION_DEPTH, TRANSPORT_DEPTH_LIMIT, nag_symbol,
    normalize_nags,
};
pub use board::{BoardState, MoveResult};
pub use database::{Database, DatabaseProperties, ImportedFileInfo, IndexInfo};
pub use error::{ChessBrowserError, Result};
pub use game_view::{
    GameViewData, GameTagsDto, GameTreeNode, annotated_game_from_tree, build_game_view,
    load_game_view, validate_annotated_move, validate_annotated_sequence,
};
pub use paste::{PasteMode, PasteOutcome, PasteRequest, ParsedPgnGame, apply_paste, parse_pgn_text, pgn_identity_hashes, serialize_buffer_to_pgn};
pub use pgn::count_games;
pub use pgn_db::{GameEdit, PgnDatabase, PgnGame};
pub use types::{
    Color, EventEntry, FilterSpec, GameDate, GameId, GameInfo, GameResult, GameTags, IngestReport,
    ListedGame, MaskConstraint, MetadataQuery, PieceType, PlayerEntry, PlayerFilter, PositionMatch, RangeFilter,
    Square, BoardFilter, piece_square_key, parse_square, square_name,
};
