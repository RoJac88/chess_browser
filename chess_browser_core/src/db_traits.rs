//! Capability traits for the three database kinds (CBDB, PGN, CBH).
//!
//! Strict `GameId` newtypes keep `CbdbGameId` / `PgnGameIndex` / `CbhGameId`
//! distinct at compile time; conversion to the wire `u32` happens only at the
//! DTO boundary. Capability traits (`GameSource`, `MetadataQueryable`, etc.)
//! encode what each kind can do so unsupported operations fail to compile or
//! via a single `Unsupported` error, instead of scattered stringly-typed
//! `Other` messages.

use crate::types::{BoardFilter, EventEntry, GameTags, ListParams, MetadataQuery, PlayerEntry};
use crate::{GameViewData, Result};

/// Which on-disk container a path refers to. Used for `Unsupported` errors
/// and for dispatch inside `AnyDatabase`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DbKind {
    Cbdb,
    Pgn,
    Cbh,
}

// ---------------------------------------------------------------------------
// Sealed helpers — prevents downstream crates from implementing traits.
// Impls live next to each concrete DB type (see `database/mod.rs`,
// `pgn_db.rs`, `chessbase/classic/mod.rs`, `chessbase/mod.rs`) to avoid
// a crate-level import cycle.

pub mod sealed {
    pub trait Sealed {}
}

// ---------------------------------------------------------------------------
// Base: every source has a copyable ID and can answer count/view.

/// Common read-only game-source capability. The associated `Id` is the strict
/// newtype for that container (`CbdbGameId`, `PgnGameIndex`, `CbhGameId`).
pub trait GameSource: sealed::Sealed {
    type Id: crate::types::GameId;

    fn game_count(&self) -> Result<u64>;
    fn load_game_view(&self, id: Self::Id) -> Result<GameViewData>;
}

// ---------------------------------------------------------------------------
// Metadata listing — all three kinds support this (CBDB via SQLite, PGN/CBH
// via in-memory catalog).

/// Paginated metadata listing (`page_games`) plus whole-table aggregations.
/// All three kinds are `MetadataQueryable`; callers generic over this trait
/// can list/sort/paginate without knowing the concrete container.
pub trait MetadataQueryable: GameSource {
    /// Paginated listing restricted to `query`. Returns `(total, page)` where
    /// `total` is 0 when `params.include_total == false`. Sorting semantics
    /// match `metadata_db::qualified_sort_expression` / `PgnDatabase::page_games`.
    /// Returns CBDB-typed `ListedGame` (PGN/CBH use their own `*Queryable` below;
    /// this split keeps strict `Id` without forcing a `ListedGame<Id>` churn
    /// in one step).
    fn page_games(
        &self,
        query: &MetadataQuery,
        params: ListParams<'_>,
    ) -> Result<(u64, Vec<crate::types::ListedGame>)>;

    fn list_players(&self) -> Result<Vec<PlayerEntry>>;
    fn list_events(&self) -> Result<Vec<EventEntry>>;
}

// Separate trait for ChessBase/PGN listed types that carry their own ID
// newtype is not yet unified: we keep the concrete return type via GAT if
// needed, but for now unify at the `AnyDatabase` enum level. The trait below
// is the CBDB-specific specialization used by `AnyDatabase` delegation.

/// Metadata listing specialized to the PGN file's `PgnListedGame` / `PgnGameIndex`.
pub trait PgnQueryable: sealed::Sealed {
    type Id: crate::types::GameId;
    fn pgn_page_games(
        &self,
        query: &MetadataQuery,
        params: ListParams<'_>,
    ) -> crate::pgn_db::PgnGamePage;
    fn pgn_list_players(&self) -> Vec<PlayerEntry>;
    fn pgn_list_events(&self) -> Vec<EventEntry>;
    fn pgn_game_count(&self) -> u32;
    fn pgn_load_game_view(&self, id: Self::Id) -> Result<GameViewData>;
}

/// Metadata listing specialized to the CBH Classic `ListedGame<CbhGameId>`.
pub trait CbhQueryable: sealed::Sealed {
    type Id: crate::types::GameId;
    fn cbh_page_games(
        &self,
        query: &MetadataQuery,
        params: ListParams<'_>,
    ) -> (u64, Vec<crate::types::CbhListedGame>);
    fn cbh_list_players(&self) -> Vec<PlayerEntry>;
    fn cbh_list_events(&self) -> Vec<EventEntry>;
}

// ---------------------------------------------------------------------------
// Position search — only CBDB exposes a position/mask index today.

/// Exact-position and mask search. Only `Database` implements this; PGN rejects
/// with `Unsupported` at call sites, CBH will in future via its own index.
pub trait PositionQueryable: GameSource {
    fn position_candidate_ids(
        &mut self,
        board: &BoardFilter,
        metadata: &MetadataQuery,
    ) -> Result<Vec<Self::Id>>;
    fn search_position_ids(&mut self, fen: &str) -> Result<Vec<Self::Id>>;
    fn search_by_mask(&mut self, constraints: &[crate::types::MaskConstraint]) -> Result<Vec<crate::types::PositionMatch>>;
}

// ---------------------------------------------------------------------------
// Mutability — CBDB (journaled soft-delete) and PGN (spliced hard-delete).

/// Writable game store. CBH does **not** implement this; attempts to compile a
/// `save_game` path against a `&ChessbaseDb` fail at trait-bound check instead
/// of a runtime `Other("read-only")` string.
pub trait MutableGameStore: GameSource {
    const SUPPORTS_SOFT_DELETE: bool;

    fn save_game(
        &mut self,
        id: Self::Id,
        edit: &crate::pgn_db::GameEdit,
    ) -> Result<()>;

    fn create_game(
        &mut self,
        initial_fen: &str,
        tags: &GameTags,
        annotations: &crate::AnnotatedGame,
    ) -> Result<Self::Id>;

    fn delete_games(&mut self, ids: &[Self::Id]) -> Result<u32>;
}

// ---------------------------------------------------------------------------
// Import — only CBDB can ingest external PGN sources with dedup/ledger.

pub trait ImportTarget: MutableGameStore {
    fn ingest_pgn_file(
        &mut self,
        path: &std::path::Path,
        opts: crate::types::IngestOptions,
    ) -> Result<crate::types::IngestReport>;
}

// ---------------------------------------------------------------------------
// Maintenance — only CBDB exposes rebuild/compact/verify.

pub trait Maintainable {
    fn rebuild_indexes(&mut self) -> Result<()>;
}
