pub mod annotation;
pub mod database;
pub mod error;
pub mod game_view;
pub mod types;

pub(crate) mod board;
pub(crate) mod format;
pub(crate) mod metadata_db;
pub(crate) mod pgn;
pub(crate) mod position_index;
pub(crate) mod storage;

pub use annotation::{AnnotatedGame, AnnotatedMove, nag_symbol};
pub use board::{BoardState, MoveResult};
pub use database::Database;
pub use error::{ChessBrowserError, Result};
pub use game_view::{GameViewData, GameTagsDto, VariationPositions, load_game_view, compute_variation_positions};
pub use types::{
    Color, GameDate, GameId, GameInfo, GameResult, GameTags, IngestReport, ListedGame,
    MaskConstraint, MetadataQuery, PieceType, PlayerFilter, PositionMatch, RangeFilter, Square,
    piece_square_key, parse_square, square_name,
};
