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

    #[error("Invalid format: {0}")]
    InvalidFormat(String),

    #[error("Database corruption: {0}")]
    DatabaseCorrupt(String),

    #[error("PGN file was not found: {0}")]
    PgnFileNotFound(String),

    #[error("Incompatible version: found {found}, supported {supported}")]
    IncompatibleVersion { found: u16, supported: u16 },

    #[error("SQLite error: {0}")]
    Sqlite(#[from] rusqlite::Error),

    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("{0}")]
    Other(String),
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
