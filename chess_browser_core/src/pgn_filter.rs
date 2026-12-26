//! Metadata filtering over PGN catalog summaries.
//!
//! This is a thin wrapper: all predicate semantics live in the shared
//! [`filter_tree`](crate::filter_tree) module (`FilterNode`/`GameFilter`),
//! which is also compiled into SQL by the CBDB metadata store. Building a
//! [`PgnFilter`] evaluates the tree with
//! [`FilterBackend::Memory`](crate::filter_tree::FilterBackend::Memory),
//! selecting the memory side of the two documented backend divergences
//! (missing date components ordering smallest; unbounded Elo ranges requiring
//! the tag). See the `filter_tree` module docs for the full contract.

use crate::filter_tree::{FilterBackend, GameFilter};
use crate::openings::OpeningKey;
use crate::types::{GameTags, MetadataQuery};

/// A precompiled metadata filter evaluated against in-memory summaries.
#[derive(Clone, Default)]
pub struct PgnFilter {
    filter: GameFilter,
}

impl PgnFilter {
    pub fn from_query(query: &MetadataQuery) -> Self {
        Self {
            filter: GameFilter::from_metadata_query(query, FilterBackend::Memory),
        }
    }

    pub fn matches(&self, tags: &GameTags, moves: u32, opening: Option<OpeningKey>) -> bool {
        self.filter.matches(tags, moves, opening)
    }

    /// Evaluates only the opening filters (see
    /// [`GameFilter::matches_opening`]).
    pub fn matches_opening(&self, opening: Option<OpeningKey>) -> bool {
        self.filter.matches_opening(opening)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::filter_tree::{testgen, FilterBackend, GameFilter};
    use crate::metadata_db::MetadataDb;
    use crate::types::{GameDate, RangeFilter};

    /// Loads `games` into a real SQLite metadata table and returns it.
    fn sql_db_with(games: &[testgen::CaseGame]) -> (tempfile::TempDir, MetadataDb) {
        let dir = tempfile::tempdir().unwrap();
        let db = MetadataDb::open(dir.path()).unwrap();
        for (i, game) in games.iter().enumerate() {
            db.append(i as u32, &game.tags, game.moves as u16).unwrap();
            db.update_opening_keys(&[(i as u32, game.opening())]).unwrap();
        }
        (dir, db)
    }

    /// The differential harness: for every generated query, the SQL backend
    /// (`metadata_db`) and the memory backend ([`PgnFilter`], via the shared
    /// [`GameFilter`] tree) must select the same games — except on queries
    /// classified as exercising one of the documented divergences, where each
    /// backend is only checked against its own tree evaluation.
    ///
    /// Deterministic: the query stream comes from an inline xorshift PRNG with
    /// fixed seeds, so failures are reproducible.
    #[test]
    fn randomized_differential_sql_vs_memory_matches() {
        let games = testgen::dataset(true);
        let (_dir, mut db) = sql_db_with(&games);

        let mut rng = testgen::XorShift::new(0x5EED_2026);
        let queries = testgen::generate_queries(&mut rng, 500);

        let mut parity_cases = 0usize;
        let mut divergence_cases = 0usize;
        for qc in &queries {
            let mut sql_ids: Vec<u32> = db
                .search(&qc.query, None)
                .unwrap()
                .into_iter()
                .map(|id| id.0)
                .collect();
            sql_ids.sort_unstable();

            let sql_tree = GameFilter::from_metadata_query(&qc.query, FilterBackend::Sql);
            let mem_tree = GameFilter::from_metadata_query(&qc.query, FilterBackend::Memory);
            let pgn = PgnFilter::from_query(&qc.query);
            let expect_sql: Vec<u32> = games
                .iter()
                .enumerate()
                .filter(|(_, g)| sql_tree.matches(&g.tags, g.moves, g.opening()))
                .map(|(i, _)| i as u32)
                .collect();
            let expect_mem: Vec<u32> = games
                .iter()
                .enumerate()
                .filter(|(_, g)| mem_tree.matches(&g.tags, g.moves, g.opening()))
                .map(|(i, _)| i as u32)
                .collect();
            let pgn_ids: Vec<u32> = games
                .iter()
                .enumerate()
                .filter(|(_, g)| pgn.matches(&g.tags, g.moves, g.opening()))
                .map(|(i, _)| i as u32)
                .collect();

            // Each backend must agree with its own tree compilation.
            assert_eq!(
                sql_ids, expect_sql,
                "SQL walker diverged from SQL-semantics tree for {}",
                qc.label
            );
            assert_eq!(
                pgn_ids, expect_mem,
                "PgnFilter diverged from memory-semantics tree for {}",
                qc.label
            );

            if qc.parity_safe {
                parity_cases += 1;
                assert_eq!(sql_ids, pgn_ids, "backend divergence for {}", qc.label);
            } else if sql_ids != pgn_ids {
                divergence_cases += 1;
            }
        }
        // Guard against the classifier silently filtering everything away.
        assert!(parity_cases >= 250, "too few parity cases: {parity_cases}");
        // And against the generator never reaching the divergence classes.
        assert!(divergence_cases > 0, "no divergence-class cases observed");
    }

    /// Pins documented divergence #1: an undated game passes a year-only
    /// *upper* date bound in memory (missing components sort smallest) but
    /// fails it in SQL (NULL never satisfies a comparison).
    #[test]
    fn pinned_divergence_max_date_bound_vs_undated_game() {
        let game = testgen::CaseGame {
            tags: GameTags::default(),
            moves: 10,
            movetext: String::new(),
        };
        let (_dir, mut db) = sql_db_with(std::slice::from_ref(&game));

        let q = MetadataQuery {
            date: Some(RangeFilter {
                min: None,
                max: Some(GameDate {
                    year: Some(2026),
                    month: None,
                    day: None,
                }),
            }),
            ..Default::default()
        };
        assert!(db.search(&q, None).unwrap().is_empty());
        assert!(PgnFilter::from_query(&q).matches(&game.tags, game.moves, game.opening()));
    }

    /// Pins documented divergence #2: `Some(RangeFilter { min: None,
    /// max: None })` Elo ranges impose nothing in SQL but reject games
    /// missing that Elo tag in memory.
    #[test]
    fn pinned_divergence_unbounded_elo_range_requires_tag_in_memory() {
        let game = testgen::CaseGame {
            tags: GameTags::default(),
            moves: 10,
            movetext: String::new(),
        };
        let (_dir, mut db) = sql_db_with(std::slice::from_ref(&game));

        let q = MetadataQuery {
            white_elo: Some(RangeFilter {
                min: None,
                max: None,
            }),
            ..Default::default()
        };
        assert_eq!(db.search(&q, None).unwrap().len(), 1);
        assert!(!PgnFilter::from_query(&q).matches(&game.tags, game.moves, game.opening()));
    }

    /// Pins documented divergence #1's degenerate corner: a lower bound whose
    /// year component is missing emits no SQL constraint at all, while the
    /// memory tuple comparison rejects undated games.
    #[test]
    fn pinned_divergence_degenerate_min_bound_is_silent_in_sql() {
        let game = testgen::CaseGame {
            tags: GameTags::default(),
            moves: 10,
            movetext: String::new(),
        };
        let (_dir, mut db) = sql_db_with(std::slice::from_ref(&game));

        let q = MetadataQuery {
            date: Some(RangeFilter {
                min: Some(GameDate {
                    year: None,
                    month: Some(6),
                    day: None,
                }),
                max: None,
            }),
            ..Default::default()
        };
        assert_eq!(db.search(&q, None).unwrap().len(), 1);
        assert!(!PgnFilter::from_query(&q).matches(&game.tags, game.moves, game.opening()));
    }
}
