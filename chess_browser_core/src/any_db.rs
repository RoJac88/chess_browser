//! Runtime `AnyDatabase` dispatch — the enum that unifies the three containers.
//!
//! The frontend receives a plain string path; which container it points at is
//! only known at runtime (`*.cbdb` directory vs `*.pgn` file vs `*.cbh` stem).
//! `AnyDatabase` centralizes that probe (`detect`) and the strict `GameId`
//! routing so Tauri commands can be written generically against capability
//! traits (`GameSource`, `MetadataQueryable`, …) instead of hand-rolled
//! `if is_pgn_path / is_chessbase_path` branches.

use std::path::{Path, PathBuf};

use crate::db_traits::DbKind;
use crate::{ChessBrowserError, Result};

/// Owned handle for any of the three database kinds. Boxed variants keep the
/// enum size close to the largest payload without `result_large_err` /
// Clippy `large_enum_variant` hits. `Database` is ~512B due to storage/index state.
pub enum AnyDatabase {
    Cbdb(Box<crate::Database>),
    Pgn(Box<crate::PgnDatabase>),
    Cbh(Box<crate::ChessbaseDb>),
}

impl AnyDatabase {
    /// Which kind `path` refers to without opening it. Probes in the same
    /// order as the file explorer (`filesystem.rs:entry_type_of`):
    /// CBDB directory → CBH stem → PGN file → None.
    pub fn detect(path: &Path) -> Option<DbKind> {
        if crate::database::is_database_dir(path) {
            return Some(DbKind::Cbdb);
        }
        if crate::is_chessbase_path(path) {
            return Some(DbKind::Cbh);
        }
        if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("pgn"))
        {
            // Require file exist check? For detection we treat suffix as PGN;
            // opening will still validate `is_file`.
            return Some(DbKind::Pgn);
        }
        // Also accept extensionless paths that are CBDB legacy dirs.
        // Already covered by is_database_dir.
        None
    }

    /// Detects `DbKind` from a string path (convenient for Tauri string args).
    pub fn detect_str(path: &str) -> Option<DbKind> {
        Self::detect(Path::new(path))
    }

    /// Opens whichever container `path` points at, using the same probe as
    /// `detect`. Returns `DatabaseMissing` / `PgnFileNotFound` etc. on failure.
    pub fn open(path: PathBuf) -> Result<Self> {
        let kind = Self::detect(&path);
        match kind {
            Some(DbKind::Cbdb) => Ok(Self::Cbdb(Box::new(crate::Database::open_reader(path)?))),
            Some(DbKind::Cbh) => Ok(Self::Cbh(Box::new(crate::ChessbaseDb::open(&path)?))),
            Some(DbKind::Pgn) => Ok(Self::Pgn(Box::new(crate::PgnDatabase::open_existing(&path)?))),
            None => Err(ChessBrowserError::Other(format!(
                "Path is not a PGN file or chess database: {}",
                path.display()
            ))),
        }
    }

    /// Opens for writing (CBDB only). PGN/CBH via `open` are readable; this
    /// helper enforces the writability check at the `AnyDatabase` layer.
    pub fn open_for_write(path: PathBuf) -> Result<Self> {
        match Self::detect(&path) {
            Some(DbKind::Cbdb) => Ok(Self::Cbdb(Box::new(crate::Database::open_writer(path)?))),
            Some(DbKind::Pgn) => Ok(Self::Pgn(Box::new(crate::PgnDatabase::open_existing(&path)?))),
            Some(DbKind::Cbh) => Err(ChessBrowserError::Unsupported {
                kind: DbKind::Cbh,
                op: "write".into(),
            }),
            None => Err(ChessBrowserError::Other(format!(
                "Path is not a PGN file or chess database: {}",
                path.display()
            ))),
        }
    }

    pub fn kind(&self) -> DbKind {
        match self {
            Self::Cbdb(_) => DbKind::Cbdb,
            Self::Pgn(_) => DbKind::Pgn,
            Self::Cbh(_) => DbKind::Cbh,
        }
    }

    pub fn path(&self) -> &Path {
        match self {
            Self::Cbdb(db) => db.path(),
            Self::Pgn(db) => db.path(),
            Self::Cbh(db) => db.path(),
        }
    }

    /// Returns `&mut Database` when this is a CBDB, else `None`.
    pub fn as_cbdb_mut(&mut self) -> Option<&mut crate::Database> {
        match self {
            Self::Cbdb(db) => Some(db),
            _ => None,
        }
    }

    /// Returns `&mut PgnDatabase` when PGN.
    pub fn as_pgn_mut(&mut self) -> Option<&mut crate::PgnDatabase> {
        match self {
            Self::Pgn(db) => Some(db),
            _ => None,
        }
    }

    /// Returns `&mut ChessbaseDb` when CBH.
    pub fn as_cbh_mut(&mut self) -> Option<&mut crate::ChessbaseDb> {
        match self {
            Self::Cbh(db) => Some(db),
            _ => None,
        }
    }

    /// Generic page over `MetadataQueryable` (CBDB) or `PgnQueryable`/`CbhQueryable`.
    /// This helper is a stop-gap to keep Tauri commands generic without forcing
    /// the frontend to switch immediately; callers should prefer bounding on the
    /// trait directly once `query_games` is unified.
    pub fn page_games(
        &self,
        query: &crate::types::MetadataQuery,
        params: crate::types::ListParams<'_>,
    ) -> Result<(u64, Vec<crate::types::ListedGame>)> {
        match self {
            Self::Cbdb(db) => crate::db_traits::MetadataQueryable::page_games(&**db, query, params),
            Self::Pgn(db) => {
                let page = crate::db_traits::PgnQueryable::pgn_page_games(&**db, query, params);
                // Convert PGN listings to generic CBDB-shaped `ListedGame` for the
                // interim unified path: ids are distinct newtypes but wire DTO is u32.
                let converted = page
                    .games
                    .into_iter()
                    .map(|g| crate::types::ListedGame {
                        id: crate::types::CbdbGameId(g.id.into()),
                        white: g.white,
                        black: g.black,
                        white_elo: g.white_elo,
                        black_elo: g.black_elo,
                        event: g.event,
                        site: g.site,
                        date: g.date,
                        round: g.round,
                        result: g.result,
                        moves: g.moves as u16,
                        deleted: false,
                        opening: g.opening,
                    })
                    .collect();
                Ok((u64::from(page.total), converted))
            }
            Self::Cbh(db) => {
                let (total, games) = crate::db_traits::CbhQueryable::cbh_page_games(&**db, query, params);
                let converted = games
                    .into_iter()
                    .map(|g| crate::types::ListedGame {
                        id: crate::types::CbdbGameId(g.id.into()),
                        white: g.white,
                        black: g.black,
                        white_elo: g.white_elo,
                        black_elo: g.black_elo,
                        event: g.event,
                        site: g.site,
                        date: g.date,
                        round: g.round,
                        result: g.result,
                        moves: g.moves,
                        deleted: g.deleted,
                        opening: g.opening,
                    })
                    .collect();
                Ok((total, converted))
            }
        }
    }
}
