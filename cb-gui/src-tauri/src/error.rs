use serde::Serialize;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandError {
    code: String,
    message: String,
}

impl CommandError {
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.to_string(),
            message: message.into(),
        }
    }
}

impl std::fmt::Display for CommandError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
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
        ChessBrowserError::InvalidFormat(msg) => CommandError::new("invalid_database", msg),
        ChessBrowserError::DatabaseCorrupt(msg) => CommandError::new("database_corrupt", msg),
        ChessBrowserError::PgnFileNotFound(msg) => {
            CommandError::new("pgn_not_found", format!("PGN file was not found: {msg}"))
        }
        ChessBrowserError::Io(e) => match e.kind() {
            std::io::ErrorKind::NotFound => CommandError::new(
                "file_not_found",
                format!("Required file was not found: {e}"),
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
    if msg.starts_with("Could not parse pasted PGN") || msg.starts_with("No moves found") {
        CommandError::new("invalid_pgn", msg)
    } else {
        cmd_error(chess_browser_core::ChessBrowserError::Other(msg))
    }
}

#[cfg(test)]
mod tests {
    use super::cmd_error;
    use chess_browser_core::ChessBrowserError;

    #[test]
    fn preserves_true_missing_database_error() {
        let error = cmd_error(ChessBrowserError::Other(
            "Database does not exist: /tmp/example.cbdb".into(),
        ));
        assert_eq!(error.code, "database_not_found");
        assert_eq!(error.message, "Database does not exist: /tmp/example.cbdb");
    }

    #[test]
    fn reports_database_corruption_separately() {
        let error = cmd_error(ChessBrowserError::DatabaseCorrupt(
            "Database index segment is missing: /tmp/mask/seg_00001.idx".into(),
        ));
        assert_eq!(error.code, "database_corrupt");
        assert!(error.message.contains("index segment"));
    }

    #[test]
    fn reports_missing_pgn_separately() {
        let error = cmd_error(ChessBrowserError::PgnFileNotFound(
            "/tmp/twic1369.pgn".into(),
        ));
        assert_eq!(error.code, "pgn_not_found");
        assert_eq!(error.message, "PGN file was not found: /tmp/twic1369.pgn");
    }

    #[test]
    fn does_not_call_an_arbitrary_missing_file_a_missing_database() {
        let error = cmd_error(ChessBrowserError::Io(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "some source file",
        )));
        assert_eq!(error.code, "file_not_found");
        assert_eq!(
            error.message,
            "Required file was not found: some source file"
        );
    }
}
