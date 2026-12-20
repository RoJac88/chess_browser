use serde::Serialize;

#[derive(Serialize, Debug, specta::Type)]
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

impl From<chess_browser_core::ChessBrowserError> for CommandError {
    fn from(e: chess_browser_core::ChessBrowserError) -> Self {
        cmd_error(e)
    }
}

impl From<String> for CommandError {
    fn from(message: String) -> Self {
        Self::new("error", message)
    }
}

/// Picks the code [`cmd_error`] assigns to an I/O problem of this kind, so
/// ad-hoc error sites can keep their own context text while still emitting
/// machine-readable codes consistent with the typed classifier. Database
/// opening keeps its dedicated `database_access_denied` vocabulary via
/// [`cmd_error`]; this helper is for generic filesystem operations.
pub fn io_error_code(kind: std::io::ErrorKind) -> &'static str {
    match kind {
        std::io::ErrorKind::NotFound => "file_not_found",
        std::io::ErrorKind::PermissionDenied => "access_denied",
        _ => "io_error",
    }
}

impl std::fmt::Display for CommandError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

/// Maps a `spawn_blocking` join error (worker panicked) onto the shared
/// `task_failed` code. Used as `.map_err(task_panicked)` after every
/// blocking-task `await`.
pub fn task_panicked<E: std::fmt::Display>(e: E) -> CommandError {
    CommandError::new("task_failed", format!("Task panicked: {e}"))
}

pub fn cmd_error(e: chess_browser_core::ChessBrowserError) -> CommandError {
    use chess_browser_core::ChessBrowserError;
    match e {
        ChessBrowserError::Cancelled => CommandError::new(
            "cancelled",
            "Query superseded by a newer request",
        ),
        // Every producer reports the on-disk version against what this build
        // supports on the same axis, so `found > supported` means a newer
        // build wrote it: an app update opens it, a migration never will.
        ChessBrowserError::IncompatibleVersion { found, supported } if found > supported => {
            CommandError::new(
                "newer_version",
                "This database was created by a newer version of Chess Browser. \
                 Update Chess Browser to open it.",
            )
        }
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
        ChessBrowserError::DatabaseMissing(message) => {
            CommandError::new("database_not_found", message)
        }
        ChessBrowserError::DatabaseAccess(message) => {
            CommandError::new("database_access_denied", message)
        }
        ChessBrowserError::PathNotFound(message) => {
            CommandError::new("file_not_found", format!("Path not found: {message}"))
        }
        ChessBrowserError::NotADirectory(message) => {
            CommandError::new("not_a_directory", format!("Not a directory: {message}"))
        }
        ChessBrowserError::ListDirectory { path, source } => CommandError::new(
            "io_error",
            format!("Could not list directory {path}: {source}"),
        ),
        ChessBrowserError::Unsupported { kind, op } => match kind {
            chess_browser_core::DbKind::Cbh => CommandError::new(
                "read_only",
                format!("ChessBase databases are read-only — {op} not supported"),
            ),
            _ => CommandError::new(
                "unsupported",
                format!("Unsupported operation '{op}' for {kind:?} database"),
            ),
        },
        ChessBrowserError::Tracker(message) => CommandError::new("tracker_error", message),
        ChessBrowserError::Other(message) => CommandError::new("error", message),
        other => CommandError::new("error", other.to_string()),
    }
}

pub fn paste_error(e: chess_browser_core::ChessBrowserError) -> CommandError {
    match e {
        chess_browser_core::ChessBrowserError::PasteParse(msg) => {
            CommandError::new("invalid_pgn", msg)
        }
        other => cmd_error(other),
    }
}

#[cfg(test)]
mod tests {
    use super::{cmd_error, paste_error};
    use chess_browser_core::ChessBrowserError;

    #[test]
    fn preserves_true_missing_database_error() {
        let error = cmd_error(ChessBrowserError::DatabaseMissing(
            "/tmp/example.cbdb".into(),
        ));
        assert_eq!(error.code, "database_not_found");
        assert_eq!(error.message, "/tmp/example.cbdb");
    }

    #[test]
    fn classifies_typed_database_access_errors() {
        let error = cmd_error(ChessBrowserError::DatabaseAccess(
            "/tmp/example.cbdb: permission denied".into(),
        ));
        assert_eq!(error.code, "database_access_denied");

        let paste = paste_error(ChessBrowserError::PasteParse(
            "Could not parse pasted PGN: bad token".into(),
        ));
        assert_eq!(paste.code, "invalid_pgn");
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

    #[test]
    fn classifies_explorer_listing_errors() {
        let missing = cmd_error(ChessBrowserError::PathNotFound("/media/jellybox".into()));
        assert_eq!(missing.code, "file_not_found");
        assert_eq!(missing.message, "Path not found: /media/jellybox");

        let not_dir = cmd_error(ChessBrowserError::NotADirectory("/tmp/games.pgn".into()));
        assert_eq!(not_dir.code, "not_a_directory");
        assert_eq!(not_dir.message, "Not a directory: /tmp/games.pgn");

        let failed = cmd_error(ChessBrowserError::ListDirectory {
            path: "/media/jellybox".into(),
            source: std::io::Error::other("host is down"),
        });
        assert_eq!(failed.code, "io_error");
        assert!(failed.message.contains("/media/jellybox"));
        assert!(failed.message.contains("host is down"));
    }

    #[test]
    fn generic_io_operations_use_generic_access_denied_code() {
        assert_eq!(
            super::io_error_code(std::io::ErrorKind::PermissionDenied),
            "access_denied"
        );
        assert_eq!(
            super::io_error_code(std::io::ErrorKind::NotFound),
            "file_not_found"
        );
        assert_eq!(super::io_error_code(std::io::ErrorKind::Other), "io_error");
    }
}
