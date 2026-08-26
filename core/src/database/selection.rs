//! Game selections: one shared definition of "which games did the user
//! pick" for both frontends, resolved against either a [`Database`] (CBDB)
//! or a [`PgnDatabase`] (PGN catalog).

use std::collections::HashSet;

use super::Database;
use crate::{
    Result,
    types::{BoardFilter, CbdbGameId, MetadataQuery},
};

/// Filter part of an all-matching selection: a metadata query plus an
/// optional board (position/mask) constraint.
#[derive(Debug, Clone, Default)]
pub struct SelectionFilter {
    pub metadata: MetadataQuery,
    pub board: Option<BoardFilter>,
}

impl SelectionFilter {
    fn as_ref_or_default(filter: Option<&Self>) -> &Self {
        match filter {
            Some(f) => f,
            // Cheap because every field is `Option`/`bool` and the callers
            // only read it.
            None => Self::boxed_empty(),
        }
    }

    fn boxed_empty() -> &'static Self {
        use std::sync::OnceLock;
        static EMPTY: OnceLock<SelectionFilter> = OnceLock::new();
        EMPTY.get_or_init(SelectionFilter::default)
    }
}

/// Selects a set of games either by explicit ids (user clicks, bounded) or
/// as "all games matching a filter" with optional exclusions. Resolution
/// happens inside core so huge selections never need to materialize on a
/// frontend boundary first.
#[derive(Debug, Clone)]
pub enum GameSelector {
    Ids { ids: Vec<u32> },
    AllMatching {
        // Boxed: `SelectionFilter` is much larger than the other variant.
        filter: Option<Box<SelectionFilter>>,
        exclude_ids: Vec<u32>,
    },
}

/// Counts for a selection split by soft-delete state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SelectionStats {
    pub total: u64,
    pub deletable: u64,
    pub restorable: u64,
}

impl GameSelector {
    /// Resolves the selector into concrete game ids against the CBDB store.
    ///
    /// Only used where the caller genuinely needs every id (e.g. transfer
    /// inspection); streaming consumers iterate chunks instead.
    pub fn resolve_ids(&self, db: &mut Database) -> Result<Vec<CbdbGameId>> {
        let (filter, exclude_ids) = match self {
            GameSelector::Ids { ids } => {
                return Ok(ids.iter().copied().map(CbdbGameId).collect());
            }
            GameSelector::AllMatching { filter, exclude_ids } => {
                (SelectionFilter::as_ref_or_default(filter.as_deref()), exclude_ids)
            }
        };
        let mut ids = match &filter.board {
            None => db.matching_game_ids(&filter.metadata, true)?,
            Some(board) => db.position_candidate_ids(board, &filter.metadata)?,
        };
        retain_unexcluded(&mut ids, exclude_ids);
        Ok(ids)
    }

    /// Counts how many of the selected games are active (deletable) versus
    /// soft-deleted (restorable), using SQL aggregation wherever possible so
    /// memory stays bounded even for "all matching" spans.
    pub fn stats(&self, db: &mut Database) -> Result<SelectionStats> {
        let (filter, exclude_ids) = match self {
            GameSelector::Ids { .. } => {
                let ids = self.resolve_ids(db)?;
                if ids.is_empty() {
                    return Ok(SelectionStats { total: 0, deletable: 0, restorable: 0 });
                }
                // Chunked COUNTs keep this bounded even for large manual spans.
                let total = db.count_game_ids(&ids, None)?;
                let deletable = db.count_game_ids(&ids, Some(false))?;
                return Ok(SelectionStats {
                    total,
                    deletable,
                    restorable: total - deletable,
                });
            }
            GameSelector::AllMatching { filter, exclude_ids } => {
                (SelectionFilter::as_ref_or_default(filter.as_deref()), exclude_ids)
            }
        };
        let excluded: Vec<CbdbGameId> = exclude_ids.iter().copied().map(CbdbGameId).collect();
        match &filter.board {
            None => {
                let total =
                    db.count_matching_games(&filter.metadata, None, &excluded)?;
                let deletable =
                    db.count_matching_games(&filter.metadata, Some(false), &excluded)?;
                Ok(SelectionStats {
                    total,
                    deletable,
                    restorable: total - deletable,
                })
            }
            Some(board) => {
                // Candidates are already filtered by the metadata query.
                let mut ids = db.position_candidate_ids(board, &filter.metadata)?;
                retain_unexcluded(&mut ids, exclude_ids);
                let total = ids.len() as u64;
                if total == 0 {
                    return Ok(SelectionStats { total: 0, deletable: 0, restorable: 0 });
                }
                let active = db.count_candidate_games(&ids, Some(false))?;
                Ok(SelectionStats {
                    total,
                    deletable: active,
                    restorable: total - active,
                })
            }
        }
    }

    /// Applies delete/restore for any selection shape. All-matching
    /// selectors without a board filter are resolved inside SQLite wherever
    /// possible.
    pub fn set_deleted(&self, db: &mut Database, deleted: bool) -> Result<u32> {
        let (filter, exclude_ids) = match self {
            GameSelector::Ids { .. } => {
                let ids = self.resolve_ids(db)?;
                return if deleted {
                    db.delete_games(&ids)
                } else {
                    db.restore_games(&ids)
                };
            }
            GameSelector::AllMatching { filter, exclude_ids } => {
                (SelectionFilter::as_ref_or_default(filter.as_deref()), exclude_ids)
            }
        };
        let excluded: Vec<CbdbGameId> = exclude_ids.iter().copied().map(CbdbGameId).collect();
        match &filter.board {
            None => db.mark_matching_excluding(&filter.metadata, deleted, &excluded),
            Some(board) => {
                let mut ids = db.position_candidate_ids(board, &filter.metadata)?;
                retain_unexcluded(&mut ids, exclude_ids);
                if deleted {
                    db.delete_games(&ids)
                } else {
                    db.restore_games(&ids)
                }
            }
        }
    }
}

fn retain_unexcluded(ids: &mut Vec<CbdbGameId>, exclude_ids: &[u32]) {
    if !exclude_ids.is_empty() {
        let excluded: HashSet<u32> = exclude_ids.iter().copied().collect();
        ids.retain(|id| !excluded.contains(&id.0));
    }
}
