//! Read-only ChessBase database support.
//!
//! The classic CBH format (ChessBase 6–16) is the first implemented format.
//! Newer formats (2CBH introduced with CB17) share the `.cbh` extension but
//! use a different file layout and fewer files. This module is structured to
//! accommodate them without breaking existing callers:
//!
//! * [`ChessbaseFormat`] enumerates the detected on-disk format.
//! * [`ChessbaseDb`] is an enum over per-format implementations, all behind
//!   the same `GameSource` trait.
//! * Per-format code lives in submodules (`classic`, `future::twocbh`).
//!
//! v1 decodes moves, metadata, and `.cba` annotations (comments, NAGs,
//! squares/arrows) plus the annotator name. Multimedia and keys remain
//! unsupported; see `CBH_FORMAT.md` for the full matrix.

use std::path::{Path, PathBuf};

use crate::{ChessBrowserError, Result};

pub mod classic;

/// Which ChessBase on-disk format was detected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChessbaseFormat {
    /// Classic CBH (ChessBase 6–16): `*.cbh + *.cbg + *.cbp` etc. 46-byte
    /// header + 46-byte game records in `.cbh`, 26-byte header + variable
    /// game blobs in `.cbg`.
    Classic,
    /// 2CBH (ChessBase 17+): fewer files, modern caching. Placeholder —
    /// detection is implemented but opening returns `InvalidFormat`.
    TwoCbh,
}

impl std::fmt::Display for ChessbaseFormat {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Classic => write!(f, "CBH (classic)"),
            Self::TwoCbh => write!(f, "2CBH"),
        }
    }
}

/// Detects the ChessBase format for `path` without opening any database.
/// `path` may be a `.cbh` file, a directory containing a `.cbh` file, or an
/// extensionless stem (e.g. `/data/Mega Database 2010`).
pub fn detect_format(path: &Path) -> Option<ChessbaseFormat> {
    let stem = resolve_stem(path)?;
    // 2CBH detection: presence of `*.2cbh` or marker inside `.cbh`.
    // For now, check for sibling `*.2cbh` file. Fallback is classic if
    // `*.cbh + *.cbg` exists.
    let two_cbh_path = stem.with_extension("2cbh");
    if two_cbh_path.exists() {
        return Some(ChessbaseFormat::TwoCbh);
    }
    // Also check explicit `.2cbh` path argument.
    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("2cbh")) && path.exists() {
        return Some(ChessbaseFormat::TwoCbh);
    }
    let cbh = stem.with_extension("cbh");
    let cbg = stem.with_extension("cbg");
    if cbh.exists() && cbg.exists() {
        Some(ChessbaseFormat::Classic)
    } else {
        None
    }
}

/// True when `path` (file or directory) refers to a ChessBase database.
/// Accepts `.cbh` file, stem, or directory containing `*.cbh`.
pub fn is_chessbase_path(path: &Path) -> bool {
    detect_format(path).is_some()
}

/// Returns the filesystem stem for a ChessBase database, handling:
/// * `/foo/Mega.cbh` → `/foo/Mega`
/// * `/foo/Mega.2cbh` → `/foo/Mega`
/// * `/foo/Mega` (stem without extension) → `/foo/Mega`
/// * `/foo/bar/` (directory containing `bar.cbh`) → pick first `*.cbh`
fn resolve_stem(path: &Path) -> Option<PathBuf> {
    // If path is a directory, look for a *.cbh / *.2cbh inside it.
    if path.is_dir() {
        if let Ok(entries) = std::fs::read_dir(path) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("cbh") || e.eq_ignore_ascii_case("2cbh"))
                {
                    return Some(p.with_extension(""));
                }
            }
        }
        return None;
    }

    // If path has no extension, treat it as stem.
    if path.extension().is_none() {
        // Check if stem.cbh exists, or if this is an exact file without ext.
        let cbh = path.with_extension("cbh");
        let two = path.with_extension("2cbh");
        if cbh.exists() || two.exists() || path.exists() {
            return Some(path.to_path_buf());
        }
        return Some(path.to_path_buf());
    }

    // Path has extension — strip it to stem.
    let ext = path.extension()?.to_string_lossy().to_ascii_lowercase();
    if ext == "cbh" || ext == "2cbh" {
        Some(path.with_extension(""))
    } else {
        None
    }
}

/// Read-only handle for a ChessBase database. Enum over concrete format
/// implementations so new formats can be added without changing callers.
pub enum ChessbaseDb {
    Classic(classic::ClassicDb),
    // Future: TwoCbh(twocbh::TwoCbhDb),
}

impl ChessbaseDb {
    /// Opens a ChessBase database read-only. `path` may be the `.cbh` file,
    /// the stem, or a directory containing the database.
    pub fn open(path: &Path) -> Result<Self> {
        match detect_format(path) {
            Some(ChessbaseFormat::Classic) => {
                let stem = resolve_stem(path).ok_or_else(|| {
                    ChessBrowserError::DatabaseMissing(format!("Not a ChessBase path: {}", path.display()))
                })?;
                Ok(Self::Classic(classic::ClassicDb::open(&stem)?))
            }
            // Not a version of our own format, so not `IncompatibleVersion`:
            // frontends read that as "created by a newer Chess Browser".
            Some(ChessbaseFormat::TwoCbh) => Err(ChessBrowserError::InvalidFormat(
                "2CBH databases (ChessBase 17 and later) are not supported yet; \
                 save the database as CBH or export it to PGN in ChessBase first"
                    .into(),
            )),
            None => Err(ChessBrowserError::DatabaseMissing(format!(
                "Not a ChessBase database: {}",
                path.display()
            ))),
        }
    }

    pub fn format(&self) -> ChessbaseFormat {
        match self {
            Self::Classic(_) => ChessbaseFormat::Classic,
        }
    }

    pub fn num_games(&self) -> usize {
        match self {
            Self::Classic(db) => db.num_games(),
        }
    }

    /// Record ids of all listed games. These are CBH record indices (which
    /// skip guiding-text and deleted records), NOT dense `0..num_games` —
    /// use these for whole-database transfers.
    pub fn all_game_ids(&self) -> Vec<u32> {
        match self {
            Self::Classic(db) => db.game_indices().to_vec(),
        }
    }

    /// Converts one game to canonical PGN text (tags + replayed movetext).
    /// Chess960-flagged games additionally carry `Variant "Chess960"`
    /// next to the FEN/SetUp tags.
    pub fn game_pgn_text(&self, id: u32) -> Result<String> {
        match self {
            Self::Classic(db) => db.game_pgn_text(id),
        }
    }

    /// Identity hashes for the given games, decoded without PGN
    /// serialization. Returns the deduplicated hashes plus the number of ids
    /// that could not be decoded. Used by the import fast path to decide
    /// whether a registered ChessBase source is already fully present.
    pub fn identity_hashes(&self, ids: &[u32]) -> (std::collections::HashSet<u64>, usize) {
        match self {
            Self::Classic(db) => db.identity_hashes(ids),
        }
    }

    /// Decodes many games straight into the ingest representation across the
    /// rayon pool, preserving id order (so a conversion assigns stable game
    /// ids). Decode failures come back as skips carrying the CBH record id —
    /// the same shape the PGN-text extraction path reports. Concurrency is
    /// safe: the CBG file is a read-only memory map and every other member
    /// is immutable after open (the listings page sort already runs
    /// `&ClassicDb` across rayon workers).
    pub(crate) fn games_to_ingest(
        &self,
        ids: &[u32],
    ) -> (Vec<crate::pgn::GameWithMoves>, Vec<(u32, String)>) {
        use rayon::prelude::*;
        let results: Vec<crate::Result<crate::pgn::GameWithMoves>> = ids
            .par_iter()
            .map(|&id| match self {
                Self::Classic(db) => db.game_to_ingest(id),
            })
            .collect();
        let mut games = Vec::with_capacity(ids.len());
        let mut skipped = Vec::new();
        for (&id, result) in ids.iter().zip(results) {
            match result {
                Ok(game) => games.push(game),
                Err(e) => skipped.push((id, e.to_string())),
            }
        }
        (games, skipped)
    }

    pub fn path(&self) -> &Path {
        match self {
            Self::Classic(db) => db.path(),
        }
    }
}

impl crate::db_traits::sealed::Sealed for ChessbaseDb {}

impl crate::db_traits::GameSource for ChessbaseDb {
    type Id = crate::types::CbhGameId;

    fn game_count(&self) -> crate::Result<u64> {
        Ok(self.num_games() as u64)
    }

    fn load_game_view(&self, id: Self::Id) -> crate::Result<crate::GameViewData> {
        match self {
            Self::Classic(db) => crate::db_traits::GameSource::load_game_view(db, id),
        }
    }
}

impl crate::db_traits::CbhQueryable for ChessbaseDb {
    type Id = crate::types::CbhGameId;

    fn cbh_page_games(
        &self,
        query: &crate::types::MetadataQuery,
        params: crate::types::ListParams<'_>,
    ) -> (u64, Vec<crate::types::CbhListedGame>) {
        match self {
            Self::Classic(db) => db.cbh_page_games(query, params),
        }
    }

    fn cbh_list_players(&self) -> Vec<crate::types::PlayerEntry> {
        match self {
            Self::Classic(db) => db.cbh_list_players(),
        }
    }

    fn cbh_list_events(&self) -> Vec<crate::types::EventEntry> {
        match self {
            Self::Classic(db) => db.cbh_list_events(),
        }
    }
}

/// For directory listings: check if entry path is a ChessBase DB.
/// Reuses `has_chessbase_files` for paths already known to be dirs.
pub fn has_chessbase_files(path: &Path) -> bool {
    // Cheap: check for sibling *.cbh / *.cbg without opening.
    let stem = resolve_stem(path);
    match stem {
        Some(s) => {
            let cbh = s.with_extension("cbh");
            let cbg = s.with_extension("cbg");
            cbh.exists() && cbg.exists()
        }
        None => false,
    }
}

/// Direct check for two-file presence given a stem.
pub fn is_chessbase_stem(stem: &Path) -> bool {
    stem.with_extension("cbh").exists() && stem.with_extension("cbg").exists()
}
