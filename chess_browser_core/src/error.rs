use thiserror::Error;

#[derive(Error, Debug)]
pub enum ChessBrowserError {
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    #[error("FEN parse error: {0}")]
    ParseFen(#[from] shakmaty::fen::ParseFenError),

    #[error("SAN parse error: {0}")]
    ParseSan(#[from] shakmaty::san::ParseSanError),

    #[error("SAN error: {0}")]
    San(#[from] shakmaty::san::SanError),

    #[error("UCI parse error: {0}")]
    ParseUci(#[from] shakmaty::uci::ParseUciMoveError),

    #[error("Illegal UCI move: {0}")]
    IllegalUci(#[from] shakmaty::uci::IllegalUciMoveError),

    #[error("Position error")]
    Position(Box<shakmaty::PositionError<shakmaty::Chess>>),

    #[error("UTF-8 error: {0}")]
    Utf8(#[from] std::string::FromUtf8Error),

    #[error("Data directory error: {0}")]
    DataDir(String),

    /// A path addressed by the file explorer does not exist.
    #[error("Path not found: {0}")]
    PathNotFound(String),

    /// A path addressed by the file explorer exists but is not a directory.
    #[error("Not a directory: {0}")]
    NotADirectory(String),

    /// A directory listing (open or iteration) failed. Carries the offending
    /// path so slow/flaky network filesystems produce actionable messages.
    #[error("Could not list directory {path}: {source}")]
    ListDirectory {
        path: String,
        source: std::io::Error,
    },

    #[error("Invalid format: {0}")]
    InvalidFormat(String),

    #[error("Database corruption: {0}")]
    DatabaseCorrupt(String),

    #[error("PGN file was not found: {0}")]
    PgnFileNotFound(String),

    /// A database directory (or a required file in it) does not exist.
    /// Classified as `database_not_found` by frontends; previously matched
    /// against the prose prefix "Database does not exist:".
    #[error("Database does not exist: {0}")]
    DatabaseMissing(String),

    /// The database exists but could not be opened or read. Classified as
    /// `database_access_denied` by frontends; previously matched against
    /// the prose prefixes "Permission denied while opening database" /
    /// "Could not access database".
    #[error("Could not access database: {0}")]
    DatabaseAccess(String),

    /// Pasted text is not usable chess PGN. Classified as `invalid_pgn` by
    /// frontends; previously matched against the prose prefixes
    /// "Could not parse pasted PGN" / "No moves found".
    #[error("{0}")]
    PasteParse(String),

    #[error("Incompatible version: found {found}, supported {supported}")]
    IncompatibleVersion { found: u16, supported: u16 },

    #[error("SQLite error: {0}")]
    Sqlite(#[from] rusqlite::Error),

    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),

    /// Operation not supported by this database kind (e.g. position search on
    /// a PGN file, or writing to a read-only ChessBase database).
    #[error("Unsupported operation '{op}' for {kind:?} database")]
    Unsupported { kind: crate::db_traits::DbKind, op: String },

    /// Tracker store/engine/provider failure. String payload only, keeping
    /// this enum small (`clippy::result_large_err` is denied).
    #[error("Tracker error: {0}")]
    Tracker(String),

    #[error("{0}")]
    Other(String),

    /// Cooperative cancellation of a long-running query (e.g. book scan
    /// superseded by a newer position). Handled silently by callers.
    #[error("Operation cancelled")]
    Cancelled,
}

pub type Result<T> = std::result::Result<T, ChessBrowserError>;

impl From<shakmaty::PositionError<shakmaty::Chess>> for ChessBrowserError {
    fn from(e: shakmaty::PositionError<shakmaty::Chess>) -> Self {
        ChessBrowserError::Position(Box::new(e))
    }
}

impl From<String> for ChessBrowserError {
    fn from(s: String) -> Self {
        ChessBrowserError::Other(s)
    }
}
