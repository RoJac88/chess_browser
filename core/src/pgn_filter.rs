//! Metadata filtering over PGN catalog summaries.
//!
//! Semantics deliberately mirror the CBDB metadata store
//! (`metadata_db::build_where_clause`) so both backends return identical
//! rows for identical filters:
//!
//! - `player` matches by **exact, case-sensitive equality** against White or
//!   Black (or one side when a color is given), like SQL `=`;
//! - `white`/`black`/`event`/`site`/`round` are case-insensitive substring
//!   matches with SQL `LIKE` wildcard semantics (`%` and `_` in the value
//!   stay wildcards); `ignore_colors` widens white/black to both columns;
//! - Elo and move-count ranges require the tag to be present; the rating
//!   difference additionally requires **both** Elo tags;
//! - dates compare per component with missing components ordering smallest,
//!   and bounds only constrain the components they carry;
//! - results compare as their encoded value, so a missing result tag never
//!   matches.
//!
//! The only known divergence from SQLite is intentional: LIKE folding is
//! ASCII-only here (`to_ascii_lowercase`) instead of SQLite's built-in
//! folding, keeping non-ASCII names byte-exact rather than locale-dependent.

use crate::types::{Color, GameDate, GameTags, MetadataQuery, RangeFilter};

/// A precompiled metadata filter evaluated against in-memory summaries.
#[derive(Clone, Default)]
pub struct PgnFilter {
    query: MetadataQuery,
}

impl PgnFilter {
    pub fn from_query(query: &MetadataQuery) -> Self {
        Self {
            query: query.clone(),
        }
    }

    pub fn matches(&self, tags: &GameTags, moves: u32) -> bool {
        let q = &self.query;

        if let Some(player) = &q.player {
            let eq = |name: Option<&String>| name.is_some_and(|n| n == &player.name);
            let hit = match player.color {
                Some(Color::White) => eq(tags.white.as_ref()),
                Some(Color::Black) => eq(tags.black.as_ref()),
                None => eq(tags.white.as_ref()) || eq(tags.black.as_ref()),
            };
            if !hit {
                return false;
            }
        }

        if let Some(needle) = &q.white {
            let hit = if q.ignore_colors {
                like_anywhere(needle, tags.white.as_deref())
                    || like_anywhere(needle, tags.black.as_deref())
            } else {
                like_anywhere(needle, tags.white.as_deref())
            };
            if !hit {
                return false;
            }
        }

        if let Some(needle) = &q.black {
            let hit = if q.ignore_colors {
                like_anywhere(needle, tags.white.as_deref())
                    || like_anywhere(needle, tags.black.as_deref())
            } else {
                like_anywhere(needle, tags.black.as_deref())
            };
            if !hit {
                return false;
            }
        }

        if !in_u16_range(tags.white_elo.map(u32::from), &q.white_elo) {
            return false;
        }
        if !in_u16_range(tags.black_elo.map(u32::from), &q.black_elo) {
            return false;
        }

        if let Some(range) = &q.rating_diff
            && (range.min.is_some() || range.max.is_some())
        {
            // SQL requires both elos to be non-NULL before computing ABS(...).
            let Some(white) = tags.white_elo else {
                return false;
            };
            let Some(black) = tags.black_elo else {
                return false;
            };
            let diff = i32::from(white) - i32::from(black);
            if !in_i32_range(Some(diff.abs()), range) {
                return false;
            }
        }

        if let Some(needle) = &q.event
            && !like_anywhere(needle, tags.event.as_deref())
        {
            return false;
        }
        if let Some(needle) = &q.site
            && !like_anywhere(needle, tags.site.as_deref())
        {
            return false;
        }
        if let Some(needle) = &q.round
            && !like_anywhere(needle, tags.round.as_deref())
        {
            return false;
        }

        if let Some(bound) = &q.date {
            // Missing date components order smallest, mirroring SQL NULLs.
            let game_date = tags.date.unwrap_or(GameDate {
                year: None,
                month: None,
                day: None,
            });
            if let Some(min) = &bound.min
                && !date_le_bound(min, game_date)
            {
                return false;
            }
            if let Some(max) = &bound.max
                && !date_ge_bound(max, game_date)
            {
                return false;
            }
        }

        if let Some(expected) = q.result
            && tags.result != Some(expected)
        {
            return false;
        }

        if !in_u32_range(Some(moves), &q.moves) {
            return false;
        }

        true
    }
}

/// SQL `LIKE '%value%'`: ASCII case-insensitive substring match where `%`
/// and `_` inside `value` keep their wildcard meaning.
fn like_anywhere(value: &str, text: Option<&str>) -> bool {
    let Some(text) = text else {
        return false;
    };
    let pattern: Vec<char> = std::iter::once('%')
        .chain(fold_ascii(value).chars())
        .chain(std::iter::once('%'))
        .collect();
    let folded: Vec<char> = fold_ascii(text).chars().collect();
    like_match(&pattern, &folded)
}

fn fold_ascii(s: &str) -> String {
    s.chars().map(|c| c.to_ascii_lowercase()).collect()
}

/// Iterative wildcard matcher over `%` / `_` / literal chars.
fn like_match(pattern: &[char], text: &[char]) -> bool {
    let (mut p, mut t) = (0usize, 0usize);
    let (mut star, mut mark) = (None::<usize>, 0usize);
    while t < text.len() {
        if p < pattern.len() && (pattern[p] == '_' || pattern[p] == text[t]) {
            p += 1;
            t += 1;
        } else if p < pattern.len() && pattern[p] == '%' {
            star = Some(p);
            p += 1;
            mark = t;
        } else if let Some(start) = star {
            p = start + 1;
            mark += 1;
            t = mark;
        } else {
            return false;
        }
    }
    while p < pattern.len() && pattern[p] == '%' {
        p += 1;
    }
    p == pattern.len()
}

fn in_u16_range(value: Option<u32>, range: &Option<RangeFilter<u16>>) -> bool {
    let Some(range) = range else {
        return true;
    };
    let Some(value) = value else {
        return false;
    };
    range.min.is_none_or(|min| value >= u32::from(min))
        && range.max.is_none_or(|max| value <= u32::from(max))
}

fn in_u32_range(value: Option<u32>, range: &Option<RangeFilter<u32>>) -> bool {
    let Some(range) = range else {
        return true;
    };
    let Some(value) = value else {
        return false;
    };
    range.min.is_none_or(|min| value >= min) && range.max.is_none_or(|max| value <= max)
}

fn in_i32_range(value: Option<i32>, range: &RangeFilter<i32>) -> bool {
    let Some(value) = value else {
        return false;
    };
    range.min.is_none_or(|min| value >= min) && range.max.is_none_or(|max| value <= max)
}

/// True when `game` satisfies a lower bound carrying `bound`'s components.
fn date_le_bound(bound: &GameDate, game: GameDate) -> bool {
    if bound.day.is_some() {
        tuple3(game) >= tuple3(*bound)
    } else if bound.month.is_some() {
        (game.year, game.month) >= (bound.year, bound.month)
    } else {
        game.year >= bound.year
    }
}

/// True when `game` satisfies an upper bound carrying `bound`'s components.
fn date_ge_bound(bound: &GameDate, game: GameDate) -> bool {
    if bound.day.is_some() {
        tuple3(game) <= tuple3(*bound)
    } else if bound.month.is_some() {
        (game.year, game.month) <= (bound.year, bound.month)
    } else {
        game.year <= bound.year
    }
}

fn tuple3(d: GameDate) -> (Option<u16>, Option<u8>, Option<u8>) {
    (d.year, d.month, d.day)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::GameResult;
    use crate::types::{Color, PlayerFilter};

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

        // Games without any date fail every dated bound.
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

    /// The same four games are loaded into a real SQLite metadata table and
    /// into a PGN file; every query in the matrix must select identical
    /// ordinal/id sets on both backends.
    #[test]
    fn filter_selection_matches_cbdb_sql() {
        use crate::metadata_db::MetadataDb;
        use crate::pgn_db::PgnDatabase;

        let fixtures: Vec<(GameTags, &str)> = vec![
            (
                GameTags {
                    white: Some("Alice".into()),
                    black: Some("Bob".into()),
                    white_elo: Some(2700),
                    black_elo: Some(2650),
                    event: Some("Zurich Open".into()),
                    site: Some("Zurich".into()),
                    date: Some(GameDate {
                        year: Some(2026),
                        month: Some(3),
                        day: Some(2),
                    }),
                    round: Some("1".into()),
                    result: Some(GameResult::WhiteWins),
                },
                "1. e4 e5 2. Nf3 Nc6",
            ),
            (
                GameTags {
                    white: Some("alice".into()),
                    black: Some("Charlie".into()),
                    site: Some("London".into()),
                    date: Some(GameDate {
                        year: Some(2025),
                        month: None,
                        day: None,
                    }),
                    result: Some(GameResult::Unknown),
                    ..Default::default()
                },
                "1. d4 d5",
            ),
            (
                GameTags {
                    white: Some("Carol".into()),
                    black: Some("Dave".into()),
                    white_elo: Some(2800),
                    black_elo: Some(2500),
                    event: Some("Winter Invitational".into()),
                    date: Some(GameDate {
                        year: Some(2026),
                        month: Some(1),
                        day: Some(15),
                    }),
                    result: Some(GameResult::Draw),
                    ..Default::default()
                },
                "1. c4 c5 2. Nf3 d5 3. d4",
            ),
            (
                GameTags {
                    white: Some("Eve".into()),
                    black: Some("Frank".into()),
                    ..Default::default()
                },
                "1. f4 e6 2. g3",
            ),
        ];

        let dir = tempfile::tempdir().unwrap();
        let mut sql_db = MetadataDb::open(dir.path()).unwrap();
        let mut pgn_text = String::new();
        for (i, (game_tags, movetext)) in fixtures.iter().enumerate() {
            let plies = movetext
                .split(' ')
                .filter(|token| !token.ends_with('.'))
                .count();
            sql_db.append(i as u32, game_tags, plies as u16).unwrap();

            let tags_block = [
                ("Event", game_tags.event.as_deref()),
                ("Site", game_tags.site.as_deref()),
                ("Date", game_tags.date.map(|d| d.to_pgn_string()).as_deref()),
                ("Round", game_tags.round.as_deref()),
                ("White", game_tags.white.as_deref()),
                ("Black", game_tags.black.as_deref()),
                (
                    "WhiteElo",
                    game_tags.white_elo.map(|v| v.to_string()).as_deref(),
                ),
                (
                    "BlackElo",
                    game_tags.black_elo.map(|v| v.to_string()).as_deref(),
                ),
                ("Result", game_tags.result.map(|r| r.as_pgn_str())),
            ]
            .map(|(key, value)| value.map(|v| format!("[{key} \"{v}\"]\n")))
            .into_iter()
            .flatten()
            .collect::<String>();
            pgn_text.push_str(&format!(
                "{tags_block}\n{movetext} {}\n\n",
                game_tags.result.map_or("*", GameResult::as_pgn_str)
            ));
        }

        let pgn_path = dir.path().join("parity.pgn");
        std::fs::write(&pgn_path, &pgn_text).unwrap();
        let pgn_db = PgnDatabase::open(&pgn_path).unwrap();
        assert_eq!(pgn_db.game_count(), fixtures.len() as u32);
        // Sanity: catalog move counts match the SQL rows.
        for (i, (_, movetext)) in fixtures.iter().enumerate() {
            let plies = movetext
                .split(' ')
                .filter(|token| !token.ends_with('.'))
                .count() as u32;
            assert_eq!(pgn_db.list_games()[i].moves, plies, "game {i}");
        }

        let cases: Vec<(&str, MetadataQuery)> = vec![
            (
                "player exact case-sensitive",
                MetadataQuery {
                    player: Some(PlayerFilter {
                        name: "Alice".into(),
                        color: None,
                    }),
                    ..Default::default()
                },
            ),
            (
                "player lowercase misses",
                MetadataQuery {
                    player: Some(PlayerFilter {
                        name: "alice".into(),
                        color: None,
                    }),
                    ..Default::default()
                },
            ),
            (
                "white substring",
                MetadataQuery {
                    white: Some("ali".into()),
                    ..Default::default()
                },
            ),
            (
                "black ignore colors",
                MetadataQuery {
                    black: Some("ob".into()),
                    ignore_colors: true,
                    ..Default::default()
                },
            ),
            (
                "white elo floor",
                MetadataQuery {
                    white_elo: Some(RangeFilter {
                        min: Some(2600),
                        max: None,
                    }),
                    ..Default::default()
                },
            ),
            (
                "rating diff band",
                MetadataQuery {
                    rating_diff: Some(RangeFilter {
                        min: Some(100),
                        max: Some(400),
                    }),
                    ..Default::default()
                },
            ),
            (
                "event like",
                MetadataQuery {
                    event: Some("%invit%".into()),
                    ..Default::default()
                },
            ),
            (
                "date year+month window",
                MetadataQuery {
                    date: Some(RangeFilter {
                        min: Some(GameDate {
                            year: Some(2025),
                            month: Some(6),
                            day: None,
                        }),
                        max: Some(GameDate {
                            year: Some(2026),
                            month: Some(2),
                            day: None,
                        }),
                    }),
                    ..Default::default()
                },
            ),
            (
                "draws only",
                MetadataQuery {
                    result: Some(GameResult::Draw),
                    ..Default::default()
                },
            ),
            (
                "short games",
                MetadataQuery {
                    moves: Some(RangeFilter {
                        min: Some(3),
                        max: Some(4),
                    }),
                    ..Default::default()
                },
            ),
        ];

        for (name, query) in cases {
            let sql_ids: Vec<u32> = sql_db
                .search(&query, None)
                .unwrap()
                .into_iter()
                .map(|id| id.0)
                .collect();
            let pgn_page = crate::pgn_db::PgnDatabase::page_games(
                &pgn_db,
                &query,
                &crate::types::ListParams {
                    sort: "id",
                    descending: false,
                    offset: 0,
                    limit: 100,
                    include_total: true,
                },
            );
            let pgn_ids: Vec<u32> = pgn_page.games.iter().map(|g| g.id.0).collect();
            assert_eq!(
                sql_ids, pgn_ids,
                "backend divergence for query {name:?}: sql={sql_ids:?} pgn={pgn_ids:?}"
            );
            assert_eq!(sql_ids.len() as u32, pgn_page.total, "{name}");
        }
    }
}
