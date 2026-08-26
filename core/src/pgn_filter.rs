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

    pub fn matches(&self, tags: &GameTags, moves: u32) -> bool {
        self.filter.matches(tags, moves)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::filter_tree::{testgen, FilterBackend, GameFilter};
    use crate::metadata_db::MetadataDb;
    use crate::types::{Color, GameDate, GameResult, PlayerFilter, RangeFilter};

    fn tags() -> GameTags {
        GameTags {
            white: Some("Alice".into()),
            black: Some("Bob".into()),
            white_elo: Some(2700),
            black_elo: None,
            event: Some("Zurich Open".into()),
            site: Some("Zurich".into()),
            date: Some(GameDate {
                year: Some(2026),
                month: Some(3),
                day: Some(2),
            }),
            round: Some("1.2".into()),
            result: Some(GameResult::WhiteWins),
        }
    }

    fn query() -> MetadataQuery {
        MetadataQuery::default()
    }

    #[test]
    fn empty_filter_matches_everything() {
        let filter = PgnFilter::from_query(&query());
        assert!(filter.matches(&tags(), 30));
    }

    #[test]
    fn player_matches_exactly_on_both_colors() {
        let mut q = MetadataQuery {
            player: Some(PlayerFilter {
                name: "alice".into(), // wrong case: SQL `=` is case-sensitive
                color: None,
            }),
            ..Default::default()
        };
        assert!(!PgnFilter::from_query(&q).matches(&tags(), 30));

        q.player.as_mut().unwrap().name = "Alice".into();
        assert!(PgnFilter::from_query(&q).matches(&tags(), 30));

        q.player.as_mut().unwrap().color = Some(Color::Black); // Alice is White
        assert!(!PgnFilter::from_query(&q).matches(&tags(), 30));

        q.player.as_mut().unwrap().name = "Bob".into();
        q.player.as_mut().unwrap().color = Some(Color::Black);
        assert!(PgnFilter::from_query(&q).matches(&tags(), 30));
    }

    #[test]
    fn substring_filters_fold_case_and_support_wildcards() {
        let mut q = MetadataQuery {
            white: Some("ali".into()),
            ..Default::default()
        };
        assert!(PgnFilter::from_query(&q).matches(&tags(), 30));
        q.white = Some("ALI".into());
        assert!(PgnFilter::from_query(&q).matches(&tags(), 30));

        // `%` stays a wildcard, matching SQL LIKE semantics.
        q.white = Some("%ob".into());
        q.ignore_colors = true;
        assert!(PgnFilter::from_query(&q).matches(&tags(), 30));

        // `_` matches exactly one character.
        q.white = Some("B_b".into());
        assert!(PgnFilter::from_query(&q).matches(&tags(), 30));
        q.white = Some("B__b".into());
        assert!(!PgnFilter::from_query(&q).matches(&tags(), 30));

        q.ignore_colors = false;
        q.white = Some("Bob".into()); // Bob is Black, colors matter now
        assert!(!PgnFilter::from_query(&q).matches(&tags(), 30));
    }

    #[test]
    fn rating_diff_requires_both_elos() {
        let q = MetadataQuery {
            rating_diff: Some(RangeFilter {
                min: Some(0),
                max: Some(500),
            }),
            ..Default::default()
        };
        // black_elo missing on the fixture.
        assert!(!PgnFilter::from_query(&q).matches(&tags(), 30));

        let mut full = tags();
        full.black_elo = Some(2650);
        assert!(PgnFilter::from_query(&q).matches(&full, 30));
    }

    #[test]
    fn date_bounds_constrain_only_their_components() {
        let mut q = query();
        q.date = Some(RangeFilter {
            min: Some(GameDate {
                year: Some(2026),
                month: Some(1),
                day: None,
            }),
            max: None,
        });
        assert!(PgnFilter::from_query(&q).matches(&tags(), 30));

        q.date = q.date.map(|mut r| {
            r.min = Some(GameDate {
                year: Some(2026),
                month: Some(4),
                day: None,
            });
            r
        });
        assert!(!PgnFilter::from_query(&q).matches(&tags(), 30));

        // A year-only upper bound admits the March date.
        q.date = Some(RangeFilter {
            min: None,
            max: Some(GameDate {
                year: Some(2026),
                month: None,
                day: None,
            }),
        });
        assert!(PgnFilter::from_query(&q).matches(&tags(), 30));

        // Games without any date fail every dated lower bound.
        let mut undated = tags();
        undated.date = None;
        q.date = Some(RangeFilter {
            min: Some(GameDate {
                year: Some(2000),
                month: None,
                day: None,
            }),
            max: None,
        });
        assert!(!PgnFilter::from_query(&q).matches(&undated, 30));
    }

    #[test]
    fn elo_ranges_require_presence() {
        let q = MetadataQuery {
            black_elo: Some(RangeFilter {
                min: Some(2000),
                max: None,
            }),
            ..Default::default()
        };
        assert!(!PgnFilter::from_query(&q).matches(&tags(), 30));
    }

    #[test]
    fn result_compares_encoded_value() {
        let mut q = MetadataQuery {
            result: Some(GameResult::Draw),
            ..Default::default()
        };
        assert!(!PgnFilter::from_query(&q).matches(&tags(), 30));
        q.result = Some(GameResult::WhiteWins);
        assert!(PgnFilter::from_query(&q).matches(&tags(), 30));
    }

    #[test]
    fn moves_range_applies_to_mainline_count() {
        let q = MetadataQuery {
            moves: Some(RangeFilter {
                min: Some(31),
                max: None,
            }),
            ..Default::default()
        };
        assert!(!PgnFilter::from_query(&q).matches(&tags(), 30));
        assert!(PgnFilter::from_query(&q).matches(&tags(), 31));
    }

    /// Loads `games` into a real SQLite metadata table and returns it.
    fn sql_db_with(games: &[testgen::CaseGame]) -> (tempfile::TempDir, MetadataDb) {
        let dir = tempfile::tempdir().unwrap();
        let db = MetadataDb::open(dir.path()).unwrap();
        for (i, game) in games.iter().enumerate() {
            db.append(i as u32, &game.tags, game.moves as u16).unwrap();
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
                .filter(|(_, g)| sql_tree.matches(&g.tags, g.moves))
                .map(|(i, _)| i as u32)
                .collect();
            let expect_mem: Vec<u32> = games
                .iter()
                .enumerate()
                .filter(|(_, g)| mem_tree.matches(&g.tags, g.moves))
                .map(|(i, _)| i as u32)
                .collect();
            let pgn_ids: Vec<u32> = games
                .iter()
                .enumerate()
                .filter(|(_, g)| pgn.matches(&g.tags, g.moves))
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
        assert!(PgnFilter::from_query(&q).matches(&game.tags, game.moves));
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
        assert!(!PgnFilter::from_query(&q).matches(&game.tags, game.moves));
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
        assert!(!PgnFilter::from_query(&q).matches(&game.tags, game.moves));
    }
}
