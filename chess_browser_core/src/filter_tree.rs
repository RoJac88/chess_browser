//! Single semantic source for metadata game-filter predicates.
//!
//! Both filter backends are compiled from the same [`FilterNode`] tree so
//! their semantics can never drift apart again:
//!
//! - the CBDB SQLite store walks the tree in [`sql_where_clause`] to emit its
//!   `WHERE` clause and bound parameters (consumed by
//!   `metadata_db::build_where_clause`);
//! - the in-memory PGN catalog evaluates the same tree against
//!   [`GameTags`](crate::types::GameTags) summaries ([`GameFilter::matches`],
//!   wrapped by `pgn_filter::PgnFilter`).
//!
//! [`GameFilter::from_metadata_query`] translates a [`MetadataQuery`] into the
//! tree. Field order of the query is preserved in
//! `GameFilter.nodes` so the SQL emitter reproduces today's clause/parameter
//! order byte-for-byte. Empty strings are **not** dropped here: both backends
//! historically honor them (`LIKE '%%'` / `= ''`). Dropping belongs to
//! `FilterSpec::into_metadata_query` (`types.rs`), which stays unchanged.
//!
//! # Encoded backend divergences
//!
//! Two behaviors differ between the backends *today*. They are kept exactly
//! as-is by encoding the difference on the node, selected via
//! [`FilterBackend`] at construction time:
//!
//! 1. **Missing date components** ([`FilterNode::Date`]). SQL compares the
//!    `date_year/date_month/date_day` columns with three-valued logic, where a
//!    NULL component never satisfies a comparison; additionally a bound whose
//!    shape is not `(year)`, `(year, month)` or `(year, month, day)` emits no
//!    constraint at all. The memory backend orders missing components
//!    smallest, so e.g. an undated game passes every year-only *upper* bound.
//!    The flag `nulls_fail = true` selects the SQL emulation for evaluation;
//!    the SQL emitter ignores the flag because it always emits SQL semantics.
//! 2. **Unbounded Elo ranges** ([`FilterNode::WhiteElo`]/[`BlackElo`]). SQL
//!    emits nothing for `Some(RangeFilter { min: None, max: None })`, while
//!    the memory evaluator rejects any game missing that Elo whenever the
//!    range node exists at all. The flag `unbounded_requires_value = true`
//!    selects the memory behavior for evaluation; the SQL emitter likewise
//!    always emits plain bound comparisons.
//!
//! Everything else is verified equivalent across backends: exact player `=`
//! (byte-exact, NULL never matches), ASCII-only case-insensitive `LIKE`
//! substring matching with live `%`/`_` wildcards (SQLite's default folding is
//! also ASCII-only), Elo/moves ranges rejecting missing values when bounded,
//! the rating-difference dual-Elo presence guard, encoded-result equality
//! (missing result never matches), move-count ranges, and the opening
//! filters (ECO ranges and name matches over the game's
//! [`OpeningKey`], which a game without a named opening never passes).

use crate::openings::{ECO_COUNT, OpeningKey, keys_named_like};
use crate::types::{Color, GameDate, GameResult, GameTags, MetadataQuery, RangeFilter};

/// Which consumer a [`GameFilter`] will be evaluated by / generated for.
///
/// The two backends agree everywhere except the two documented divergences on
/// [`FilterNode::Date`] and [`FilterNode::WhiteElo`]/[`FilterNode::BlackElo`];
/// this selects which side of each divergence the tree encodes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterBackend {
    /// SQLite metadata store (`metadata_db`): three-valued NULL comparisons.
    Sql,
    /// In-memory PGN catalog (`pgn_filter`): missing components sort smallest,
    /// unbounded ranges still require the value.
    Memory,
}

/// One AND-combined predicate over a game's tags.
#[derive(Debug, Clone)]
pub enum FilterNode {
    /// Matches everything (present so an empty query still yields one node).
    All,
    /// Exact, case-sensitive equality (SQL `=`) against White and/or Black.
    /// A missing tag never matches. `ignore_colors` plays no role here — it
    /// only ever widened the substring filters below.
    Player {
        name: String,
        color: Option<Color>,
    },
    /// Case-insensitive substring match (SQL `LIKE '%v%'`) on White; widened
    /// to both columns by `ignore_colors`. `%` and `_` inside `pattern` stay
    /// wildcards, mirroring SQL. A missing tag never matches.
    White {
        pattern: String,
        ignore_colors: bool,
    },
    /// Same as [`FilterNode::White`] against Black.
    Black {
        pattern: String,
        ignore_colors: bool,
    },
    /// Inclusive range on WhiteElo.
    ///
    /// Divergence encoding: with `min` and `max` both `None`, SQL imposes no
    /// constraint (`unbounded_requires_value == false`), while the memory
    /// backend requires the tag to be present whenever the node exists
    /// (`unbounded_requires_value == true`). When either bound is set both
    /// backends reject a missing value (SQL because `NULL >= x` is not true).
    WhiteElo {
        range: RangeFilter<u16>,
        unbounded_requires_value: bool,
    },
    /// Same as [`FilterNode::WhiteElo`] for BlackElo.
    BlackElo {
        range: RangeFilter<u16>,
        unbounded_requires_value: bool,
    },
    /// Inclusive range on `ABS(white_elo - black_elo)`; both Elo tags must be
    /// present. A range with neither bound matches everything (both backends
    /// skip the presence requirement in that case).
    RatingDiff(RangeFilter<i32>),
    /// Substring match (as [`FilterNode::White`], never color-widened).
    Event(String),
    Site(String),
    Round(String),
    /// Exact result equality on the stored encoding; a missing result tag
    /// never matches.
    Result(GameResult),
    /// Inclusive range over partial dates.
    ///
    /// Divergence encoding: `nulls_fail == true` (SQL) evaluates bounds with
    /// three-valued logic — a NULL component never satisfies a comparison and
    /// non-canonical bound shapes (e.g. year unset) impose nothing.
    /// `nulls_fail == false` (memory) treats missing components as smallest,
    /// so undated games pass upper bounds. See the module docs.
    Date {
        bounds: RangeFilter<GameDate>,
        nulls_fail: bool,
    },
    /// Inclusive range on the mainline ply count. Both backends treat this as
    /// a plain numeric range (the count is never missing).
    Moves(RangeFilter<u32>),
    /// Inclusive range of ECO codes, as the `opening_key` values it spans
    /// (see [`OpeningKey::eco_bounds`]). A game without an opening never
    /// matches.
    Eco { low: u32, high: u32 },
    /// Openings whose name contains a pattern, ignoring case, as their keys
    /// in ascending order (see [`keys_named_like`]). A game without a named
    /// opening never matches, nor does one with an ECO code alone.
    Opening(Vec<OpeningKey>),
}

/// An AND-combination of [`FilterNode`]s: the single representation of a
/// metadata filter shared by the SQL and memory backends.
#[derive(Debug, Clone, Default)]
pub struct GameFilter {
    pub nodes: Vec<FilterNode>,
}

impl GameFilter {
    /// Builds the predicate tree for `query`, encoding the divergences listed
    /// in the module docs according to `backend`.
    ///
    /// Node order follows the field order of [`MetadataQuery`], which is what
    /// pins the SQL clause/parameter order.
    pub fn from_metadata_query(query: &MetadataQuery, backend: FilterBackend) -> Self {
        let (unbounded_requires_value, nulls_fail) = match backend {
            FilterBackend::Sql => (false, true),
            FilterBackend::Memory => (true, false),
        };

        let mut nodes = Vec::new();
        if let Some(player) = &query.player {
            nodes.push(FilterNode::Player {
                name: player.name.clone(),
                color: player.color,
            });
        }
        if let Some(pattern) = &query.white {
            nodes.push(FilterNode::White {
                pattern: pattern.clone(),
                ignore_colors: query.ignore_colors,
            });
        }
        if let Some(pattern) = &query.black {
            nodes.push(FilterNode::Black {
                pattern: pattern.clone(),
                ignore_colors: query.ignore_colors,
            });
        }
        if let Some(range) = &query.white_elo {
            nodes.push(FilterNode::WhiteElo {
                range: range.clone(),
                unbounded_requires_value,
            });
        }
        if let Some(range) = &query.black_elo {
            nodes.push(FilterNode::BlackElo {
                range: range.clone(),
                unbounded_requires_value,
            });
        }
        if let Some(range) = &query.rating_diff {
            nodes.push(FilterNode::RatingDiff(range.clone()));
        }
        if let Some(value) = &query.event {
            nodes.push(FilterNode::Event(value.clone()));
        }
        if let Some(value) = &query.site {
            nodes.push(FilterNode::Site(value.clone()));
        }
        if let Some(bounds) = &query.date {
            nodes.push(FilterNode::Date {
                bounds: bounds.clone(),
                nulls_fail,
            });
        }
        if let Some(result) = query.result {
            nodes.push(FilterNode::Result(result));
        }
        if let Some(value) = &query.round {
            nodes.push(FilterNode::Round(value.clone()));
        }
        if let Some(range) = &query.moves {
            nodes.push(FilterNode::Moves(range.clone()));
        }
        if let Some(range) = &query.eco {
            let (low, high) = OpeningKey::eco_bounds(
                range.min.unwrap_or(0),
                range.max.unwrap_or(ECO_COUNT - 1),
            );
            nodes.push(FilterNode::Eco { low, high });
        }
        if let Some(pattern) = &query.opening {
            nodes.push(FilterNode::Opening(keys_named_like(pattern)));
        }
        if nodes.is_empty() {
            nodes.push(FilterNode::All);
        }
        Self { nodes }
    }

    /// Evaluates the AND-combination against in-memory tag summaries.
    pub fn matches(&self, tags: &GameTags, moves: u32, opening: Option<OpeningKey>) -> bool {
        self.nodes.iter().all(|node| node.matches(tags, moves, opening))
    }

    /// Evaluates only the opening predicates ([`FilterNode::Eco`],
    /// [`FilterNode::Opening`]), for callers that check the others their
    /// own way.
    pub fn matches_opening(&self, opening: Option<OpeningKey>) -> bool {
        self.nodes.iter().all(|node| node.matches_opening(opening))
    }
}

impl FilterNode {
    /// Evaluates this single predicate.
    pub fn matches(&self, tags: &GameTags, moves_count: u32, opening: Option<OpeningKey>) -> bool {
        match self {
            FilterNode::All => true,
            FilterNode::Player { name, color } => {
                let eq = |side: Option<&String>| side.is_some_and(|value| value == name);
                match color {
                    Some(Color::White) => eq(tags.white.as_ref()),
                    Some(Color::Black) => eq(tags.black.as_ref()),
                    None => eq(tags.white.as_ref()) || eq(tags.black.as_ref()),
                }
            }
            FilterNode::White {
                pattern,
                ignore_colors,
            } => {
                like_anywhere(pattern, tags.white.as_deref())
                    || (*ignore_colors && like_anywhere(pattern, tags.black.as_deref()))
            }
            FilterNode::Black {
                pattern,
                ignore_colors,
            } => {
                like_anywhere(pattern, tags.black.as_deref())
                    || (*ignore_colors && like_anywhere(pattern, tags.white.as_deref()))
            }
            FilterNode::WhiteElo {
                range,
                unbounded_requires_value,
            } => elo_in_range(tags.white_elo, range, *unbounded_requires_value),
            FilterNode::BlackElo {
                range,
                unbounded_requires_value,
            } => elo_in_range(tags.black_elo, range, *unbounded_requires_value),
            FilterNode::RatingDiff(range) => {
                if range.min.is_none() && range.max.is_none() {
                    return true;
                }
                // Both backends require both Elo values before computing ABS().
                let (Some(white), Some(black)) = (tags.white_elo, tags.black_elo) else {
                    return false;
                };
                let diff = (i32::from(white) - i32::from(black)).abs();
                range.min.is_none_or(|min| diff >= min)
                    && range.max.is_none_or(|max| diff <= max)
            }
            FilterNode::Event(pattern) => like_anywhere(pattern, tags.event.as_deref()),
            FilterNode::Site(pattern) => like_anywhere(pattern, tags.site.as_deref()),
            FilterNode::Round(pattern) => like_anywhere(pattern, tags.round.as_deref()),
            FilterNode::Result(expected) => tags.result == Some(*expected),
            FilterNode::Date { bounds, nulls_fail } => date_in_range(tags.date, bounds, *nulls_fail),
            FilterNode::Moves(range) => {
                range.min.is_none_or(|min| moves_count >= min)
                    && range.max.is_none_or(|max| moves_count <= max)
            }
            FilterNode::Eco { .. } | FilterNode::Opening(_) => self.matches_opening(opening),
        }
    }

    /// Evaluates an opening predicate; every other node passes.
    pub fn matches_opening(&self, opening: Option<OpeningKey>) -> bool {
        match self {
            FilterNode::Eco { low, high } => {
                opening.is_some_and(|key| (*low..=*high).contains(&key.get()))
            }
            FilterNode::Opening(keys) => {
                opening.is_some_and(|key| keys.binary_search(&key).is_ok())
            }
            _ => true,
        }
    }
}

fn elo_in_range(
    value: Option<u16>,
    range: &RangeFilter<u16>,
    unbounded_requires_value: bool,
) -> bool {
    let bounded = range.min.is_some() || range.max.is_some();
    if !bounded && !unbounded_requires_value {
        // SQL emits nothing for an unbounded range node.
        return true;
    }
    // Bounded SQL comparisons fail on NULL; the memory backend rejects a
    // missing value whenever the node exists (documented divergence).
    let Some(value) = value else {
        return false;
    };
    range.min.is_none_or(|min| u32::from(value) >= u32::from(min))
        && range.max.is_none_or(|max| u32::from(value) <= u32::from(max))
}

fn date_in_range(
    game: Option<GameDate>,
    bounds: &RangeFilter<GameDate>,
    nulls_fail: bool,
) -> bool {
    // SQL sees three independent nullable columns; an absent date row is
    // indistinguishable from one with all components unknown.
    let game = game.unwrap_or(GameDate {
        year: None,
        month: None,
        day: None,
    });
    if let Some(min) = &bounds.min {
        let ok = if nulls_fail {
            sql_date_min_ok(min, game)
        } else {
            date_le_bound(min, game)
        };
        if !ok {
            return false;
        }
    }
    if let Some(max) = &bounds.max {
        let ok = if nulls_fail {
            sql_date_max_ok(max, game)
        } else {
            date_ge_bound(max, game)
        };
        if !ok {
            return false;
        }
    }
    true
}

/// Emulates `add_date_min_constraint`'s SQL expressions with three-valued
/// logic: every comparison involving a NULL component is "not true", and
/// non-canonical shapes emit no constraint at all.
fn sql_date_min_ok(bound: &GameDate, g: GameDate) -> bool {
    match (bound.year, bound.month, bound.day) {
        (Some(y), None, None) => g.year.is_some_and(|v| v >= y),
        (Some(y), Some(m), None) => {
            g.year.is_some_and(|v| v > y)
                || (g.year == Some(y) && g.month.is_some_and(|v| v >= m))
        }
        (Some(y), Some(m), Some(d)) => {
            g.year.is_some_and(|v| v > y)
                || (g.year == Some(y) && g.month.is_some_and(|v| v > m))
                || (g.year == Some(y) && g.month == Some(m) && g.day.is_some_and(|v| v >= d))
        }
        _ => true,
    }
}

/// Emulates `add_date_max_constraint`'s SQL expressions (see
/// [`sql_date_min_ok`]).
fn sql_date_max_ok(bound: &GameDate, g: GameDate) -> bool {
    match (bound.year, bound.month, bound.day) {
        (Some(y), None, None) => g.year.is_some_and(|v| v <= y),
        (Some(y), Some(m), None) => {
            g.year.is_some_and(|v| v < y)
                || (g.year == Some(y) && g.month.is_some_and(|v| v <= m))
        }
        (Some(y), Some(m), Some(d)) => {
            g.year.is_some_and(|v| v < y)
                || (g.year == Some(y) && g.month.is_some_and(|v| v < m))
                || (g.year == Some(y) && g.month == Some(m) && g.day.is_some_and(|v| v <= d))
        }
        _ => true,
    }
}

/// True when `game` satisfies a lower bound carrying `bound`'s components
/// (missing components order smallest).
fn date_le_bound(bound: &GameDate, game: GameDate) -> bool {
    if bound.day.is_some() {
        tuple3(game) >= tuple3(*bound)
    } else if bound.month.is_some() {
        (game.year, game.month) >= (bound.year, bound.month)
    } else {
        game.year >= bound.year
    }
}

/// True when `game` satisfies an upper bound carrying `bound`'s components
/// (missing components order smallest).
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

/// SQL `LIKE '%value%'`: ASCII case-insensitive substring match where `%`
/// and `_` inside `value` keep their wildcard meaning. Matches SQLite's
/// default folding (ASCII letters only), keeping non-ASCII names byte-exact.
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

/// Boxed SQLite parameter, matching `metadata_db`'s historical signature.
pub type SqlParams = Vec<Box<dyn rusqlite::types::ToSql>>;
/// Emits `metadata_db`'s WHERE clause from the shared tree. The output text
/// and parameter order are identical to the pre-tree implementation for every
/// [`MetadataQuery`] (pinned by fragment tests below).
pub fn sql_where_clause(filter: &GameFilter) -> (String, SqlParams) {
    let mut sql = String::from("WHERE 1=1");
    let mut params: SqlParams = Vec::new();
    for node in &filter.nodes {
        emit_node(node, &mut sql, &mut params);
    }
    (sql, params)
}

fn push_like(sql: &mut String, params: &mut SqlParams, column: &str, value: &str) {
    sql.push_str(&format!(" AND {column} LIKE '%' || ? || '%'"));
    params.push(Box::new(value.to_string()));
}

fn push_eq(sql: &mut String, params: &mut SqlParams, column: &str, value: &str) {
    sql.push_str(&format!(" AND {column} = ?"));
    params.push(Box::new(value.to_string()));
}

fn push_i64_cmp(sql: &mut String, params: &mut SqlParams, expr: &str, op: &str, value: i64) {
    sql.push_str(&format!(" AND {expr} {op} ?"));
    params.push(Box::new(value));
}

fn emit_node(node: &FilterNode, sql: &mut String, params: &mut SqlParams) {
    match node {
        // `All` contributes nothing, exactly like an empty query's bare
        // `WHERE 1=1`.
        FilterNode::All => {}
        FilterNode::Player { name, color } => match color {
            Some(Color::White) => push_eq(sql, params, "white", name),
            Some(Color::Black) => push_eq(sql, params, "black", name),
            None => {
                sql.push_str(" AND (white = ? OR black = ?)");
                params.push(Box::new(name.clone()));
                params.push(Box::new(name.clone()));
            }
        },
        FilterNode::White {
            pattern,
            ignore_colors,
        } => {
            if *ignore_colors {
                sql.push_str(" AND (white LIKE '%' || ? || '%' OR black LIKE '%' || ? || '%')");
                params.push(Box::new(pattern.clone()));
                params.push(Box::new(pattern.clone()));
            } else {
                push_like(sql, params, "white", pattern);
            }
        }
        FilterNode::Black {
            pattern,
            ignore_colors,
        } => {
            if *ignore_colors {
                sql.push_str(" AND (white LIKE '%' || ? || '%' OR black LIKE '%' || ? || '%')");
                params.push(Box::new(pattern.clone()));
                params.push(Box::new(pattern.clone()));
            } else {
                push_like(sql, params, "black", pattern);
            }
        }
        // The `unbounded_requires_value` divergence is evaluation-only: SQL
        // bound comparisons already reject NULL, and an unbounded range emits
        // no clause at all.
        FilterNode::WhiteElo { range, .. } => emit_elo(sql, params, "white_elo", range),
        FilterNode::BlackElo { range, .. } => emit_elo(sql, params, "black_elo", range),
        FilterNode::RatingDiff(range) => {
            if range.min.is_none() && range.max.is_none() {
                return;
            }
            sql.push_str(" AND white_elo IS NOT NULL AND black_elo IS NOT NULL");
            if let Some(min) = range.min {
                push_i64_cmp(sql, params, "ABS(white_elo - black_elo)", ">=", i64::from(min));
            }
            if let Some(max) = range.max {
                push_i64_cmp(sql, params, "ABS(white_elo - black_elo)", "<=", i64::from(max));
            }
        }
        FilterNode::Event(value) => push_like(sql, params, "event", value),
        FilterNode::Site(value) => push_like(sql, params, "site", value),
        FilterNode::Round(value) => push_like(sql, params, "round", value),
        FilterNode::Result(result) => {
            let encoded = crate::metadata_db::encode_result(&Some(*result)).unwrap();
            sql.push_str(" AND result = ?");
            params.push(Box::new(encoded));
        }
        // The `nulls_fail` divergence is evaluation-only: this emitter *is*
        // the SQL side of it.
        FilterNode::Date { bounds, .. } => {
            emit_date_min(&bounds.min, sql, params);
            emit_date_max(&bounds.max, sql, params);
        }
        FilterNode::Moves(range) => {
            if let Some(min) = range.min {
                push_i64_cmp(sql, params, "moves", ">=", i64::from(min));
            }
            if let Some(max) = range.max {
                push_i64_cmp(sql, params, "moves", "<=", i64::from(max));
            }
        }
        // NULL (not classified) and 0 (no named opening) fall below every
        // bound.
        FilterNode::Eco { low, high } => {
            push_i64_cmp(sql, params, "opening_key", ">=", i64::from(*low));
            push_i64_cmp(sql, params, "opening_key", "<=", i64::from(*high));
        }
        // The keys are integers this program computed, written as literals:
        // a name can match thousands of openings, past SQLite's limit on
        // bound parameters.
        FilterNode::Opening(keys) => {
            if keys.is_empty() {
                sql.push_str(" AND 0");
            } else {
                let list: Vec<String> = keys.iter().map(|key| key.get().to_string()).collect();
                sql.push_str(&format!(" AND opening_key IN ({})", list.join(",")));
            }
        }
    }
}

fn emit_elo(sql: &mut String, params: &mut SqlParams, column: &str, range: &RangeFilter<u16>) {
    if let Some(min) = range.min {
        push_i64_cmp(sql, params, column, ">=", i64::from(min));
    }
    if let Some(max) = range.max {
        push_i64_cmp(sql, params, column, "<=", i64::from(max));
    }
}

fn emit_date_min(min: &Option<GameDate>, sql: &mut String, params: &mut SqlParams) {
    let date = match min {
        Some(d) => d,
        None => return,
    };
    match (date.year, date.month, date.day) {
        (Some(y), None, None) => {
            push_i64_cmp(sql, params, "date_year", ">=", i64::from(y));
        }
        (Some(y), Some(m), None) => {
            sql.push_str(" AND (date_year > ? OR (date_year = ? AND date_month >= ?))");
            params.push(Box::new(i64::from(y)));
            params.push(Box::new(i64::from(y)));
            params.push(Box::new(i64::from(m)));
        }
        (Some(y), Some(m), Some(d)) => {
            sql.push_str(
                " AND (date_year > ? OR (date_year = ? AND date_month > ?) OR (date_year = ? AND date_month = ? AND date_day >= ?))",
            );
            for value in [
                i64::from(y),
                i64::from(y),
                i64::from(m),
                i64::from(y),
                i64::from(m),
                i64::from(d),
            ] {
                params.push(Box::new(value));
            }
        }
        // Non-canonical bound shapes emit no constraint (historical behavior).
        _ => {}
    }
}

fn emit_date_max(max: &Option<GameDate>, sql: &mut String, params: &mut SqlParams) {
    let date = match max {
        Some(d) => d,
        None => return,
    };
    match (date.year, date.month, date.day) {
        (Some(y), None, None) => {
            push_i64_cmp(sql, params, "date_year", "<=", i64::from(y));
        }
        (Some(y), Some(m), None) => {
            sql.push_str(" AND (date_year < ? OR (date_year = ? AND date_month <= ?))");
            params.push(Box::new(i64::from(y)));
            params.push(Box::new(i64::from(y)));
            params.push(Box::new(i64::from(m)));
        }
        (Some(y), Some(m), Some(d)) => {
            sql.push_str(
                " AND (date_year < ? OR (date_year = ? AND date_month < ?) OR (date_year = ? AND date_month = ? AND date_day <= ?))",
            );
            for value in [
                i64::from(y),
                i64::from(y),
                i64::from(m),
                i64::from(y),
                i64::from(m),
                i64::from(d),
            ] {
                params.push(Box::new(value));
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{GameResult, PlayerFilter};

    fn sql_for(query: &MetadataQuery) -> (String, usize) {
        let filter = GameFilter::from_metadata_query(query, FilterBackend::Sql);
        let (text, params) = sql_where_clause(&filter);
        (text, params.len())
    }

    #[test]
    fn empty_query_emits_bare_where() {
        assert_eq!(sql_for(&MetadataQuery::default()), ("WHERE 1=1".into(), 0));
    }

    #[test]
    fn player_fragments_match_historical_sql() {
        let q = MetadataQuery {
            player: Some(PlayerFilter {
                name: "Alice".into(),
                color: Some(Color::White),
            }),
            ..Default::default()
        };
        assert_eq!(sql_for(&q), ("WHERE 1=1 AND white = ?".into(), 1));

        let q = MetadataQuery {
            player: Some(PlayerFilter {
                name: "Alice".into(),
                color: Some(Color::Black),
            }),
            ..Default::default()
        };
        assert_eq!(sql_for(&q), ("WHERE 1=1 AND black = ?".into(), 1));

        let q = MetadataQuery {
            player: Some(PlayerFilter {
                name: "Alice".into(),
                color: None,
            }),
            ..Default::default()
        };
        assert_eq!(
            sql_for(&q),
            ("WHERE 1=1 AND (white = ? OR black = ?)".into(), 2)
        );
    }

    #[test]
    fn substring_fragments_match_historical_sql() {
        let q = MetadataQuery {
            white: Some("ali".into()),
            ..Default::default()
        };
        assert_eq!(
            sql_for(&q),
            ("WHERE 1=1 AND white LIKE '%' || ? || '%'".into(), 1)
        );

        let q = MetadataQuery {
            black: Some("ob".into()),
            ignore_colors: true,
            ..Default::default()
        };
        assert_eq!(
            sql_for(&q),
            (
                "WHERE 1=1 AND (white LIKE '%' || ? || '%' OR black LIKE '%' || ? || '%')".into(),
                2
            )
        );

        let q = MetadataQuery {
            event: Some("open".into()),
            site: Some("zrh".into()),
            round: Some("1".into()),
            ..Default::default()
        };
        let (text, params) = sql_for(&q);
        assert_eq!(
            text,
            "WHERE 1=1 AND event LIKE '%' || ? || '%' AND site LIKE '%' || ? || '%' \
             AND round LIKE '%' || ? || '%'"
        );
        assert_eq!(params, 3);
    }

    #[test]
    fn elo_rating_and_moves_fragments_match_historical_sql() {
        let q = MetadataQuery {
            white_elo: Some(RangeFilter {
                min: Some(2600),
                max: None,
            }),
            black_elo: Some(RangeFilter {
                min: None,
                max: Some(2700),
            }),
            rating_diff: Some(RangeFilter {
                min: Some(100),
                max: Some(400),
            }),
            moves: Some(RangeFilter {
                min: Some(3),
                max: Some(u32::MAX),
            }),
            ..Default::default()
        };
        let (text, params) = sql_for(&q);
        assert_eq!(
            text,
            "WHERE 1=1 AND white_elo >= ? AND black_elo <= ? \
             AND white_elo IS NOT NULL AND black_elo IS NOT NULL \
             AND ABS(white_elo - black_elo) >= ? AND ABS(white_elo - black_elo) <= ? \
             AND moves >= ? AND moves <= ?"
        );
        assert_eq!(params, 6);

        // Unbounded ranges emit nothing (the empty-elo-range divergence is
        // invisible on the SQL side).
        let q = MetadataQuery {
            white_elo: Some(RangeFilter {
                min: None,
                max: None,
            }),
            rating_diff: Some(RangeFilter {
                min: None,
                max: None,
            }),
            moves: Some(RangeFilter {
                min: None,
                max: None,
            }),
            ..Default::default()
        };
        assert_eq!(sql_for(&q), ("WHERE 1=1".into(), 0));
    }

    #[test]
    fn date_fragments_match_historical_sql() {
        let min_only = |min: Option<GameDate>, max: Option<GameDate>| MetadataQuery {
            date: Some(RangeFilter { min, max }),
            ..Default::default()
        };

        let q = min_only(
            Some(GameDate {
                year: Some(2020),
                month: None,
                day: None,
            }),
            None,
        );
        assert_eq!(sql_for(&q), ("WHERE 1=1 AND date_year >= ?".into(), 1));

        let q = min_only(
            Some(GameDate {
                year: Some(2020),
                month: Some(1),
                day: None,
            }),
            None,
        );
        assert_eq!(
            sql_for(&q),
            (
                "WHERE 1=1 AND (date_year > ? OR (date_year = ? AND date_month >= ?))".into(),
                3
            )
        );

        let q = min_only(
            Some(GameDate {
                year: Some(2020),
                month: Some(1),
                day: Some(15),
            }),
            None,
        );
        assert_eq!(
            sql_for(&q),
            (
                "WHERE 1=1 AND (date_year > ? OR (date_year = ? AND date_month > ?) OR \
                 (date_year = ? AND date_month = ? AND date_day >= ?))"
                    .into(),
                6
            )
        );

        let q = min_only(
            None,
            Some(GameDate {
                year: Some(2026),
                month: None,
                day: None,
            }),
        );
        assert_eq!(sql_for(&q), ("WHERE 1=1 AND date_year <= ?".into(), 1));

        let q = min_only(
            None,
            Some(GameDate {
                year: Some(2026),
                month: Some(2),
                day: None,
            }),
        );
        assert_eq!(
            sql_for(&q),
            (
                "WHERE 1=1 AND (date_year < ? OR (date_year = ? AND date_month <= ?))".into(),
                3
            )
        );

        let q = min_only(
            None,
            Some(GameDate {
                year: Some(2026),
                month: Some(2),
                day: Some(28),
            }),
        );
        assert_eq!(
            sql_for(&q),
            (
                "WHERE 1=1 AND (date_year < ? OR (date_year = ? AND date_month < ?) OR \
                 (date_year = ? AND date_month = ? AND date_day <= ?))"
                    .into(),
                6
            )
        );

        // Non-canonical shapes stay silent, and a fully-empty range emits
        // nothing.
        let degenerate = GameDate {
            year: None,
            month: Some(3),
            day: None,
        };
        assert_eq!(
            sql_for(&min_only(Some(degenerate), None)),
            ("WHERE 1=1".into(), 0)
        );
        assert_eq!(
            sql_for(&min_only(
                Some(GameDate {
                    year: Some(2020),
                    month: None,
                    day: Some(9)
                }),
                None
            )),
            ("WHERE 1=1".into(), 0)
        );
        assert_eq!(
            sql_for(&MetadataQuery {
                date: Some(RangeFilter {
                    min: None,
                    max: None
                }),
                ..Default::default()
            }),
            ("WHERE 1=1".into(), 0)
        );
    }

    #[test]
    fn result_node_encodes_stored_value() {
        let q = MetadataQuery {
            result: Some(GameResult::Draw),
            ..Default::default()
        };
        assert_eq!(sql_for(&q), ("WHERE 1=1 AND result = ?".into(), 1));
    }

    fn tags_fixture() -> GameTags {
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
            round: Some("1.2".into()),
            result: Some(GameResult::WhiteWins),
        }
    }

    fn node_filter(nodes: Vec<FilterNode>) -> GameFilter {
        GameFilter { nodes }
    }

    #[test]
    fn date_flag_switches_evaluation_semantics() {
        let undated = GameTags {
            date: None,
            ..Default::default()
        };
        let bounds = RangeFilter {
            min: None,
            max: Some(GameDate {
                year: Some(2026),
                month: None,
                day: None,
            }),
        };

        // Memory mode: missing components sort smallest, so the undated game
        // satisfies the upper bound.
        let memory = node_filter(vec![FilterNode::Date {
            bounds: bounds.clone(),
            nulls_fail: false,
        }]);
        assert!(memory.matches(&undated, 0, None));

        // SQL mode: NULL never satisfies a comparison.
        let sql_mode = node_filter(vec![FilterNode::Date {
            bounds,
            nulls_fail: true,
        }]);
        assert!(!sql_mode.matches(&undated, 0, None));
    }

    #[test]
    fn unbounded_elo_flag_switches_evaluation_semantics() {
        let no_elo = GameTags::default();
        let unbounded = RangeFilter {
            min: None,
            max: None,
        };

        let memory = node_filter(vec![FilterNode::WhiteElo {
            range: unbounded.clone(),
            unbounded_requires_value: true,
        }]);
        assert!(!memory.matches(&no_elo, 0, None));

        let sql_mode = node_filter(vec![FilterNode::WhiteElo {
            range: unbounded,
            unbounded_requires_value: false,
        }]);
        assert!(sql_mode.matches(&no_elo, 0, None));
    }

    #[test]
    fn like_matcher_edges_agree_with_sql() {
        let tags = tags_fixture();
        // `%` alone matches any present tag, `_` needs one char so it misses
        // empty strings, and folding is ASCII-only.
        let f = |needle: &str| {
            node_filter(vec![FilterNode::White {
                pattern: needle.into(),
                ignore_colors: false,
            }])
            .matches(&tags, 0, None)
        };
        assert!(f("%"));
        assert!(f("_lic_")); // `_` fills in A…e around "lic"
        assert!(f("ALI"));
        assert!(!f("bob")); // Bob is Black
        let empty_named = GameTags {
            white: Some("".into()),
            ..tags_fixture()
        };
        assert!(!node_filter(vec![FilterNode::White {
            pattern: "_".into(),
            ignore_colors: false,
        }])
        .matches(&empty_named, 0, None));
        assert!(node_filter(vec![FilterNode::White {
            pattern: "%".into(),
            ignore_colors: false,
        }])
        .matches(&empty_named, 0, None));
    }
}

/// Deterministic fixtures for the cross-backend differential tests. Lives
/// here so both the predicate-level suite (`pgn_filter.rs`) and the
/// catalog-level suite (`pgn_db.rs`) exercise byte-identical datasets and
/// query streams without an external PRNG dependency.
#[cfg(test)]
pub(crate) mod testgen {
    use super::*;
    use crate::types::PlayerFilter;

    /// Tiny deterministic xorshift64* stream (no external `rand` dep).
    pub(crate) struct XorShift(u64);

    impl XorShift {
        pub(crate) fn new(seed: u64) -> Self {
            Self(seed | 1)
        }

        fn next_u64(&mut self) -> u64 {
            let mut x = self.0;
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            self.0 = x;
            x
        }

        fn below(&mut self, n: usize) -> usize {
            (self.next_u64() % n as u64) as usize
        }

        fn percent_chance(&mut self, percent: u64) -> bool {
            self.next_u64() % 100 < percent
        }
    }

    /// One dataset game: tags plus the mainline ply count, with movetext whose
    /// parsed ply count equals `moves` (empty only in full-move-range mode,
    /// where the game is never serialized to PGN).
    pub(crate) struct CaseGame {
        pub tags: GameTags,
        pub moves: u32,
        pub movetext: String,
    }

    impl CaseGame {
        /// The game's opening, classified from its movetext.
        pub(crate) fn opening(&self) -> Option<OpeningKey> {
            let mut board = crate::board::BoardState::new(None).ok()?;
            let mut positions = vec![board.hash()];
            for san in self.movetext.split_ascii_whitespace().filter(|t| !t.ends_with('.')) {
                board.apply_san_with_uci(san).ok()?;
                positions.push(board.hash());
            }
            crate::openings::classify_key(positions)
        }
    }

    pub(crate) struct QueryCase {
        pub label: String,
        pub query: MetadataQuery,
        /// False when the query provably lands in one of the documented
        /// backend-divergence classes; cross-backend equality is then not
        /// asserted (each backend is checked against its own tree instead).
        pub parity_safe: bool,
    }

    const RUY_PREFIXES: [&str; 9] = [
        "",
        "1. e4",
        "1. e4 e5",
        "1. e4 e5 2. Nf3",
        "1. e4 e5 2. Nf3 Nc6",
        "1. e4 e5 2. Nf3 Nc6 3. Bb5",
        "1. e4 e5 2. Nf3 Nc6 3. Bb5 a6",
        "1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 4. Ba4",
        "1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 4. Ba4 Nf6",
    ];

    fn ruy(moves: u32) -> &'static str {
        RUY_PREFIXES[moves as usize]
    }

    /// A dataset deliberately covering every filter corner: mixed-case and
    /// unicode names, Elo edges 0/65535, missing/unknown dates of every shape
    /// (including the degenerate ones that trigger the preserved backend
    /// divergences), all four result encodings plus a missing result, empty
    /// needles vs wildcard-bearing data, and ply counts from 0 upward.
    ///
    /// With `full_move_range`, one game carries a huge ply count that no small
    /// PGN movetext can express; pass `false` for suites that also serialize
    /// the games to real PGN files.
    pub(crate) fn dataset(full_move_range: bool) -> Vec<CaseGame> {
        let tag = |white: &str,
                   black: &str,
                   white_elo: Option<u16>,
                   black_elo: Option<u16>,
                   event: Option<&str>,
                   site: Option<&str>,
                   date: Option<GameDate>,
                   round: Option<&str>,
                   result: Option<GameResult>| GameTags {
            white: Some(white.into()),
            black: Some(black.into()),
            white_elo,
            black_elo,
            event: event.map(Into::into),
            site: site.map(Into::into),
            date,
            round: round.map(Into::into),
            result,
        };
        let ymd = |y: u16, m: u8, d: u8| GameDate {
            year: Some(y),
            month: Some(m),
            day: Some(d),
        };

        let mut games = vec![
            // 0: fully-populated reference row.
            CaseGame {
                tags: tag(
                    "Alice",
                    "Bob",
                    Some(2700),
                    Some(2650),
                    Some("Zurich Open"),
                    Some("Zurich"),
                    Some(ymd(2026, 3, 2)),
                    Some("1"),
                    Some(GameResult::WhiteWins),
                ),
                moves: 4,
                movetext: ruy(4).into(),
            },
            // 1: lowercase name variant, year-only date, unknown result.
            CaseGame {
                tags: tag(
                    "alice",
                    "Charlie",
                    None,
                    None,
                    None,
                    Some("London"),
                    Some(GameDate {
                        year: Some(2025),
                        month: None,
                        day: None,
                    }),
                    None,
                    Some(GameResult::Unknown),
                ),
                moves: 2,
                movetext: ruy(2).into(),
            },
            // 2: one-sided Elo (rating-diff presence guard), month-only date.
            CaseGame {
                tags: tag(
                    "Carol",
                    "Dave",
                    Some(2800),
                    None,
                    Some("Winter Invitational"),
                    None,
                    Some(GameDate {
                        year: Some(2026),
                        month: Some(1),
                        day: None,
                    }),
                    None,
                    Some(GameResult::Draw),
                ),
                moves: 5,
                movetext: "1. c4 c5 2. Nf3 d5 3. d4".into(),
            },
            // 3: nothing but names and a draw — the undated/untagged corner.
            CaseGame {
                tags: tag(
                    "Eve",
                    "Frank",
                    None,
                    None,
                    None,
                    None,
                    None,
                    None,
                    Some(GameResult::Draw),
                ),
                moves: 0,
                movetext: String::new(),
            },
            // 4: unicode names, Elo edges 0/65535, wildcard-looking data.
            CaseGame {
                tags: tag(
                    "Török, Zsófia",
                    "Кирилл",
                    Some(0),
                    Some(65535),
                    Some("%Open%"),
                    Some("A_B"),
                    Some(GameDate {
                        year: Some(2020),
                        month: Some(1),
                        day: None,
                    }),
                    Some("2.1"),
                    Some(GameResult::BlackWins),
                ),
                moves: 8,
                movetext: ruy(8).into(),
            },
            // 5: degenerate date (year missing, month present), missing
            // result tag entirely.
            CaseGame {
                tags: tag(
                    "Robert",
                    "Alice",
                    Some(2700),
                    Some(2700),
                    None,
                    None,
                    Some(GameDate {
                        year: None,
                        month: Some(1),
                        day: None,
                    }),
                    None,
                    None,
                ),
                moves: 3,
                movetext: "1. f4 d5 2. e4".into(),
            },
            // 6: day present but month unknown ("2020.??.09").
            CaseGame {
                tags: tag(
                    "Bob",
                    "alice",
                    None,
                    None,
                    None,
                    None,
                    Some(GameDate {
                        year: Some(2020),
                        month: None,
                        day: Some(9),
                    }),
                    Some("1"),
                    Some(GameResult::Draw),
                ),
                moves: 1,
                movetext: ruy(1).into(),
            },
            // 7: same-player-both-sides, duplicate of row 0's date.
            CaseGame {
                tags: tag(
                    "Alice",
                    "Alice",
                    Some(2650),
                    Some(2650),
                    Some("Zurich Open"),
                    Some("Zurich"),
                    Some(ymd(2026, 3, 2)),
                    Some("1.2"),
                    Some(GameResult::Draw),
                ),
                moves: 5,
                movetext: ruy(5).into(),
            },
            // 8: cyrillic/latin mix flipped, turn-of-the-century date.
            CaseGame {
                tags: tag(
                    "Кирилл",
                    "Török, Zsófia",
                    Some(2000),
                    Some(2100),
                    None,
                    None,
                    Some(ymd(1999, 12, 31)),
                    Some("3"),
                    Some(GameResult::WhiteWins),
                ),
                moves: 7,
                movetext: ruy(7).into(),
            },
        ];

        // 9: all-unknown date ("????.??.??"); in full-move-range mode it also
        // carries a ply count at the top of the stored range.
        if full_move_range {
            games.push(CaseGame {
                tags: tag(
                    "X",
                    "Y",
                    None,
                    None,
                    None,
                    None,
                    Some(GameDate {
                        year: None,
                        month: None,
                        day: None,
                    }),
                    None,
                    Some(GameResult::Unknown),
                ),
                moves: u16::MAX as u32,
                movetext: String::new(),
            });
        } else {
            games.push(CaseGame {
                tags: tag(
                    "X",
                    "Y",
                    None,
                    None,
                    None,
                    None,
                    Some(GameDate {
                        year: None,
                        month: None,
                        day: None,
                    }),
                    None,
                    Some(GameResult::Unknown),
                ),
                moves: 2,
                movetext: ruy(2).into(),
            });
        }
        games
    }

    /// Serializes a [`CaseGame`] to PGN text. Only valid for datasets built
    /// with `full_move_range == false` (movetext must exist).
    pub(crate) fn game_to_pgn(game: &CaseGame) -> String {
        let t = &game.tags;
        let tags_block: String = [
            ("Event", t.event.clone()),
            ("Site", t.site.clone()),
            ("Date", t.date.map(|d| d.to_pgn_string())),
            ("Round", t.round.clone()),
            ("White", t.white.clone()),
            ("Black", t.black.clone()),
            ("WhiteElo", t.white_elo.map(|v| v.to_string())),
            ("BlackElo", t.black_elo.map(|v| v.to_string())),
            (
                "Result",
                t.result.map(|r| r.as_pgn_str().to_string()),
            ),
        ]
        .into_iter()
        .filter_map(|(key, value)| value.map(|v| format!("[{key} \"{v}\"]\n")))
        .collect();
        let terminator = t.result.map_or("*", GameResult::as_pgn_str);
        let moves_part = if game.movetext.is_empty() {
            terminator.to_string()
        } else {
            format!("{} {terminator}", game.movetext)
        };
        format!("{tags_block}\n{moves_part}\n\n")
    }

    const NAMES: &[&str] = &[
        "Alice",
        "alice",
        "Bob",
        "Török, Zsófia",
        "Кирилл",
        "",
        "Nobody",
    ];
    const NEEDLES: &[&str] = &[
        "",
        "a",
        "A",
        "ali",
        "OB",
        "ob",
        "%",
        "_",
        "%urich%",
        "zürich",
        "ир",
        "A_B",
        "Török",
        "invit",
        "1.",
        "2",
    ];
    const YEARS: [u16; 4] = [1999, 2020, 2025, 2026];
    const MONTHS: [u8; 4] = [1, 3, 6, 12];
    const DAYS: [u8; 2] = [15, 28];

    fn needle<'a>(rng: &mut XorShift) -> &'a str {
        NEEDLES[rng.below(NEEDLES.len())]
    }

    fn elo_range(rng: &mut XorShift) -> Option<RangeFilter<u16>> {
        let (min, max) = match rng.below(9) {
            0 => return None,
            1 => (None, None),
            2 => (Some(0), None),
            3 => (None, Some(65535)),
            4 => (Some(2600), None),
            5 => (None, Some(2700)),
            6 => (Some(2600), Some(2800)),
            7 => (Some(65535), Some(65535)),
            _ => (Some(2000), Some(2100)),
        };
        Some(RangeFilter { min, max })
    }

    fn rating_diff_range(rng: &mut XorShift) -> Option<RangeFilter<i32>> {
        let (min, max) = match rng.below(7) {
            0 => return None,
            1 => (None, None),
            2 => (Some(0), None),
            3 => (None, Some(10)),
            4 => (Some(50), Some(300)),
            5 => (Some(1000), None),
            _ => (Some(-100), Some(100)),
        };
        Some(RangeFilter { min, max })
    }

    /// Name needles: matching the dataset's Ruy Lopez lines at several
    /// depths, other names, nothing, and the empty needle (any name).
    const OPENING_NEEDLES: [&str; 7] =
        ["ruy lopez", "Morphy", "KING'S", "English", "Sicilian", "no such opening", ""];

    /// ECO ranges around the dataset's openings (B00, C20 to C77 and the
    /// English and Bird lines), open-ended and empty ones included.
    fn eco_range(rng: &mut XorShift) -> Option<RangeFilter<u16>> {
        let eco = |code: &str| crate::openings::parse_eco(code);
        let (min, max) = match rng.below(8) {
            0 => (None, None),
            1 => (eco("C60"), eco("C99")),
            2 => (eco("C44"), None),
            3 => (None, eco("C40")),
            4 => (eco("B00"), eco("B00")),
            5 => (eco("A00"), eco("A99")),
            6 => (eco("D00"), eco("E99")),
            _ => (eco("C70"), eco("C70")),
        };
        Some(RangeFilter { min, max })
    }

    fn moves_range(rng: &mut XorShift) -> Option<RangeFilter<u32>> {
        let (min, max) = match rng.below(8) {
            0 => return None,
            1 => (None, None),
            2 => (Some(0), None),
            3 => (None, Some(3)),
            4 => (Some(2), Some(4)),
            5 => (Some(0), Some(u32::MAX)),
            6 => (Some(u16::MAX as u32), None),
            _ => (Some(u32::MAX), None),
        };
        Some(RangeFilter { min, max })
    }

    /// Date bounds of every shape, including boundary dates ("2020",
    /// "2020.01", "2020.01.15") and the degenerate shapes that trip the
    /// documented divergences (classifier marks them not parity-safe).
    fn date_bound(rng: &mut XorShift) -> Option<GameDate> {
        let y = YEARS[rng.below(YEARS.len())];
        let m = MONTHS[rng.below(MONTHS.len())];
        let d = DAYS[rng.below(DAYS.len())];
        match rng.below(12) {
            0..=3 => None,
            4 => Some(GameDate {
                year: Some(y),
                month: None,
                day: None,
            }),
            5 => Some(GameDate {
                year: Some(y),
                month: Some(m),
                day: None,
            }),
            6 => Some(GameDate {
                year: Some(y),
                month: Some(m),
                day: Some(d),
            }),
            7 => Some(GameDate {
                year: Some(2026),
                month: Some(3),
                day: Some(2),
            }),
            8 => Some(GameDate {
                year: Some(2020),
                month: Some(1),
                day: None,
            }),
            9 => Some(GameDate {
                year: Some(2020),
                month: Some(1),
                day: Some(15),
            }),
            // Degenerate shapes below — divergence territory.
            10 => Some(GameDate {
                year: None,
                month: Some(m),
                day: None,
            }),
            _ => Some(GameDate {
                year: Some(y),
                month: None,
                day: Some(d),
            }),
        }
    }

    /// True when a bound has one of the canonical shapes whose SQL emission is
    /// non-silent; anything else (year unset, or day set while month is not)
    /// belongs to the divergence classes.
    fn canonical_min(bound: &GameDate) -> bool {
        matches!(
            (bound.year, bound.month, bound.day),
            (Some(_), None, None) | (Some(_), Some(_), None) | (Some(_), Some(_), Some(_))
        )
    }

    /// Queries are parity-safe unless they hit a documented divergence class:
    /// any upper date bound (SQL NULL logic vs missing-components-smallest),
    /// non-canonical lower date bounds (silent in SQL), or unbounded Elo
    /// ranges (presence required only in memory).
    fn parity_safe(query: &MetadataQuery) -> bool {
        let empty_elo =
            |range: &Option<RangeFilter<u16>>| matches!(range, Some(r) if r.min.is_none() && r.max.is_none());
        let date_risky = query.date.as_ref().is_some_and(|bounds| {
            bounds.max.is_some()
                || bounds
                    .min
                    .as_ref()
                    .is_some_and(|min| !canonical_min(min))
        });
        !date_risky && !empty_elo(&query.white_elo) && !empty_elo(&query.black_elo)
    }

    /// Generates `count` deterministic [`MetadataQuery`] variants mixing empty
    /// strings, wildcards, unicode, elo edges, boundary dates, partial ranges
    /// and move-count extremes.
    pub(crate) fn generate_queries(rng: &mut XorShift, count: usize) -> Vec<QueryCase> {
        // The opening filters draw from their own stream, so adding them left
        // every other part of the generated queries as it was.
        let mut opening_rng = XorShift::new(0x0EC0_2026);
        let mut out = Vec::with_capacity(count);
        for _ in 0..count {
            let mut query = MetadataQuery::default();
            let mut label: Vec<&str> = Vec::new();

            if rng.percent_chance(40) {
                let name = NAMES[rng.below(NAMES.len())];
                let color = match rng.below(3) {
                    0 => None,
                    1 => Some(Color::White),
                    _ => Some(Color::Black),
                };
                label.push("player");
                query.player = Some(PlayerFilter {
                    name: (*name).to_string(),
                    color,
                });
            }
            if rng.percent_chance(50) {
                label.push("white~");
                query.white = Some((*needle(rng)).to_string());
            }
            if rng.percent_chance(50) {
                label.push("black~");
                query.black = Some((*needle(rng)).to_string());
            }
            query.ignore_colors = rng.percent_chance(30);
            if rng.percent_chance(40) {
                label.push("white_elo");
                query.white_elo = elo_range(rng);
            }
            if rng.percent_chance(40) {
                label.push("black_elo");
                query.black_elo = elo_range(rng);
            }
            if rng.percent_chance(30) {
                label.push("rating_diff");
                query.rating_diff = rating_diff_range(rng);
            }
            if rng.percent_chance(40) {
                label.push("event~");
                query.event = Some((*needle(rng)).to_string());
            }
            if rng.percent_chance(40) {
                label.push("site~");
                query.site = Some((*needle(rng)).to_string());
            }
            if rng.percent_chance(35) {
                label.push("date");
                let (min, max) = match rng.below(8) {
                    0 => (None, None),
                    1..=3 => (date_bound(rng), None),
                    4..=6 => (None, date_bound(rng)),
                    _ => (date_bound(rng), date_bound(rng)),
                };
                query.date = Some(RangeFilter { min, max });
            }
            if rng.percent_chance(25) {
                label.push("result");
                query.result = Some(match rng.below(4) {
                    0 => GameResult::WhiteWins,
                    1 => GameResult::BlackWins,
                    2 => GameResult::Draw,
                    _ => GameResult::Unknown,
                });
            }
            if rng.percent_chance(25) {
                label.push("round~");
                query.round = Some((*needle(rng)).to_string());
            }
            if rng.percent_chance(40) {
                label.push("moves");
                query.moves = moves_range(rng);
            }
            if opening_rng.percent_chance(30) {
                label.push("eco");
                query.eco = eco_range(&mut opening_rng);
            }
            if opening_rng.percent_chance(25) {
                label.push("opening~");
                query.opening =
                    Some(OPENING_NEEDLES[opening_rng.below(OPENING_NEEDLES.len())].to_string());
            }

            let safe = parity_safe(&query);
            let fields = if label.is_empty() {
                "empty".to_string()
            } else {
                label.join("+")
            };
            out.push(QueryCase {
                label: format!(
                    "[{fields}]{}",
                    if safe { "" } else { " (divergence-class)" }
                ),
                query,
                parity_safe: safe,
            });
        }
        out
    }
}
