use serde::Serialize;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandError {
    code: String,
    message: String,
}

impl CommandError {
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        Self { code: code.to_string(), message: message.into() }
    }
}

pub fn cmd_error(e: chess_browser_core::ChessBrowserError) -> CommandError {
    use chess_browser_core::ChessBrowserError;
    match e {
        ChessBrowserError::IncompatibleVersion { found, supported } => CommandError::new(
            "incompatible_version",
            format!(
                "This database was created by an older version of Chess Browser (version {found}); \
                 this app requires version {supported}. It cannot be opened."
            ),
        ),
        ChessBrowserError::InvalidFormat(msg) => {
            CommandError::new("invalid_database", msg)
        }
        ChessBrowserError::Io(e) => match e.kind() {
            std::io::ErrorKind::NotFound => CommandError::new(
                "database_not_found",
                format!("Database file was not found: {e}"),
            ),
            std::io::ErrorKind::PermissionDenied => CommandError::new(
                "database_access_denied",
                format!("Permission denied while opening the database: {e}"),
            ),
            _ => CommandError::new("io_error", e.to_string()),
        },
        ChessBrowserError::Other(message) if message.starts_with("Database does not exist:") => {
            CommandError::new("database_not_found", message)
        }
        ChessBrowserError::Other(message)
            if message.starts_with("Permission denied while opening database")
                || message.starts_with("Could not access database") =>
        {
            CommandError::new("database_access_denied", message)
        }
        ChessBrowserError::Other(message) => CommandError::new("error", message),
        other => CommandError::new("error", other.to_string()),
    }
}

pub fn paste_error(e: chess_browser_core::ChessBrowserError) -> CommandError {
    let msg = e.to_string();
    if msg.starts_with("Could not parse pasted PGN")
        || msg.starts_with("No moves found")
    {
        CommandError::new("invalid_pgn", msg)
    } else {
        cmd_error(chess_browser_core::ChessBrowserError::Other(msg))
    }
}
