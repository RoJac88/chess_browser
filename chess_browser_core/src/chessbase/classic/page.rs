#![allow(clippy::collapsible_if)]

use rayon::prelude::*;

use crate::types::{GameDate, ListParams, MetadataQuery};

use super::ClassicDb;

fn contains_ignore_ascii_case(hay: &str, needle_lower: &str) -> bool {
    if needle_lower.is_empty() { return true; }
    let hay_bytes = hay.as_bytes();
    let needle_bytes = needle_lower.as_bytes();
    if needle_bytes.len() > hay_bytes.len() { return false; }
    hay_bytes.windows(needle_bytes.len()).any(|w| w.eq_ignore_ascii_case(needle_bytes))
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum SortKey {
    Id(u32),
    Text(Option<String>),
    Num(Option<u32>),
    Date(GameDate),
}

fn sort_key(
    sort: &str,
    idx: u32,
    tags: &crate::types::GameTags,
    moves: u32,
    opening: Option<crate::openings::OpeningKey>,
) -> SortKey {
    match sort {
        "id" => SortKey::Id(idx),
        "white" => SortKey::Text(tags.white.as_deref().map(str::to_ascii_lowercase)),
        "black" => SortKey::Text(tags.black.as_deref().map(str::to_ascii_lowercase)),
        "event" => SortKey::Text(tags.event.as_deref().map(str::to_ascii_lowercase)),
        "site" => SortKey::Text(tags.site.as_deref().map(str::to_ascii_lowercase)),
        "round" => SortKey::Text(tags.round.as_deref().map(str::to_ascii_lowercase)),
        "white_elo" => SortKey::Num(tags.white_elo.map(u32::from)),
        "black_elo" => SortKey::Num(tags.black_elo.map(u32::from)),
        "moves" => SortKey::Num(Some(moves)),
        "result" => SortKey::Text(tags.result.map(|r| r.as_pgn_str().to_string())),
        "eco" | "opening" => SortKey::Num(opening.map(crate::openings::OpeningKey::get)),
        "date" => SortKey::Date(tags.date.unwrap_or(GameDate { year: None, month: None, day: None })),
        _ => SortKey::Date(tags.date.unwrap_or(GameDate { year: None, month: None, day: None })),
    }
}

fn is_empty_query(q: &MetadataQuery) -> bool {
    q.player.is_none()
        && q.white.is_none()
        && q.black.is_none()
        && !q.ignore_colors
        && q.white_elo.is_none()
        && q.black_elo.is_none()
        && q.rating_diff.is_none()
        && q.event.is_none()
        && q.site.is_none()
        && q.date.is_none()
        && q.result.is_none()
        && q.round.is_none()
        && q.moves.is_none()
        && q.eco.is_none()
        && q.opening.is_none()
}

impl ClassicDb {
    /// Efficient paged listing like `PgnDatabase::page_games` — no CBG decode.
    /// Builds `Vec<(SortKey, idx)>` for matches only, sorts, then materializes window.
    /// Optimized for 4.4M Mega: fast path for empty filter + id/date sorts, partial sort for window.
    pub fn page_games(
        &self,
        query: &MetadataQuery,
        params: ListParams<'_>,
    ) -> (u64, Vec<crate::types::CbhListedGame>) {
        // Fast path: empty filter + id sort = direct slice of game_indices (already sorted by id)
        if is_empty_query(query) && params.sort == "id" {
            let total = if params.include_total {
                self.game_indices.len() as u64
            } else {
                0
            };
            let start = (params.offset as usize).min(self.game_indices.len());
            let end = start.saturating_add(params.limit as usize).min(self.game_indices.len());
            // Handle descending by reversing slice view
            let games: Vec<crate::types::CbhListedGame> = if params.descending {
                let len = self.game_indices.len();
                let rev_start = len.saturating_sub(end);
                let rev_end = len.saturating_sub(start);
                self.game_indices[rev_start..rev_end]
                    .iter()
                    .rev()
                    .filter_map(|&idx| self.listed_game(idx as usize))
                    .collect()
            } else {
                self.game_indices[start..end]
                    .iter()
                    .filter_map(|&idx| self.listed_game(idx as usize))
                    .collect()
            };
            return (total, games);
        }

        let filter = crate::pgn_filter::PgnFilter::from_query(query);
        let empty_filter = is_empty_query(query);
        let mut keyed: Vec<(SortKey, u32)> = Vec::new();
        // Reserve for unfiltered to avoid realloc
        if empty_filter {
            keyed.reserve(self.game_indices.len());
        }

        // Build keyed vector — parallel for large N
        if empty_filter {
            // No filter — avoid per-row GameTags clone for filter check
            // Parallel map for sort keys
            keyed = match params.sort {
                "date" => self.game_indices.par_iter().map(|&idx| {
                    let date = self.tournaments.date(
                        self.cbh_entries[idx as usize].tournament_id()
                    ).unwrap_or(GameDate { year: None, month: None, day: None });
                    (SortKey::Date(date), idx)
                }).collect(),
                "white" => self.game_indices.par_iter().map(|&idx| {
                    let w = self.players.name(self.cbh_entries[idx as usize].white_id());
                    (SortKey::Text(w.map(|s| s.to_ascii_lowercase())), idx)
                }).collect(),
                "black" => self.game_indices.par_iter().map(|&idx| {
                    let b = self.players.name(self.cbh_entries[idx as usize].black_id());
                    (SortKey::Text(b.map(|s| s.to_ascii_lowercase())), idx)
                }).collect(),
                "event" => self.game_indices.par_iter().map(|&idx| {
                    let ev = self.tournaments.name(self.cbh_entries[idx as usize].tournament_id());
                    (SortKey::Text(ev.map(|s| s.to_ascii_lowercase())), idx)
                }).collect(),
                "moves" => self.game_indices.par_iter().map(|&idx| (SortKey::Num(Some(0)), idx)).collect(),
                "eco" | "opening" => self.game_indices.par_iter().map(|&idx| {
                    let opening = self.cbh_entries[idx as usize].opening();
                    (SortKey::Num(opening.map(crate::openings::OpeningKey::get)), idx)
                }).collect(),
                _ => {
                    // For other sorts, fallback to full tags (still cheaper than before for date/white etc)
                    self.game_indices.par_iter().filter_map(|&idx| {
                        let tags = self.tags_for(idx as usize)?;
                        let opening = self.cbh_entries[idx as usize].opening();
                        Some((sort_key(params.sort, idx, &tags, 0, opening), idx))
                    }).collect()
                }
            };
        } else {
            // Filtered — use fast path without building GameTags for every row, parallel
            // Pre-lower filter strings once
            let player_lower = query.player.as_ref().map(|p| p.name.to_ascii_lowercase());
            let white_lower = query.white.as_deref().map(|s| s.to_ascii_lowercase());
            let black_lower = query.black.as_deref().map(|s| s.to_ascii_lowercase());
            let event_lower = query.event.as_deref().map(|s| s.to_ascii_lowercase());
            let site_lower = query.site.as_deref().map(|s| s.to_ascii_lowercase());
            let round_lower = query.round.as_deref().map(|s| s.to_ascii_lowercase());
            // Clone query fields needed inside parallel closure (they are small)
            let query_clone = query.clone();
            let filter_clone = filter.clone();
            keyed = self.game_indices.par_iter().filter_map(|&idx| {
                let entry = &self.cbh_entries[idx as usize];
                // Fast checks: player/white/black/event/site/round/result/date/moves
                if let Some(pf) = &query_clone.player {
                    let needle = player_lower.as_deref().unwrap();
                    let white_ok = self.players.matches(entry.white_id(), needle);
                    let black_ok = self.players.matches(entry.black_id(), needle);
                    let matches = match pf.color {
                        Some(crate::types::Color::White) => white_ok,
                        Some(crate::types::Color::Black) => black_ok,
                        None => white_ok || black_ok,
                    };
                    if !matches { return None; }
                }
                if let Some(needle) = white_lower.as_deref() {
                    if !self.players.matches(entry.white_id(), needle) { return None; }
                }
                if let Some(needle) = black_lower.as_deref() {
                    if !self.players.matches(entry.black_id(), needle) { return None; }
                }
                if let Some(needle) = event_lower.as_deref() {
                    let ev = self.tournaments.name(entry.tournament_id()).unwrap_or("");
                    if !contains_ignore_ascii_case(ev, needle) { return None; }
                }
                if let Some(needle) = site_lower.as_deref() {
                    let site = self.tournaments.place(entry.tournament_id()).unwrap_or("");
                    if !contains_ignore_ascii_case(site, needle) { return None; }
                }
                if let Some(needle) = round_lower.as_deref() {
                    let r = entry.round().map(|v| v.to_string()).unwrap_or_default();
                    if !contains_ignore_ascii_case(&r, needle) { return None; }
                }
                if let Some(wanted) = query_clone.result {
                    let got = entry.result().unwrap_or(crate::types::GameResult::Unknown);
                    if got != wanted { return None; }
                }
                if let Some(range) = &query_clone.date {
                    let d = self.tournaments.date(entry.tournament_id());
                    let d_val = d.unwrap_or(GameDate { year: None, month: None, day: None });
                    if let Some(min) = range.min { if d_val < min { return None; } }
                    if let Some(max) = range.max { if d_val > max { return None; } }
                }
                if let Some(range) = &query_clone.moves {
                    let m = 0u32;
                    if let Some(min) = range.min { if m < min { return None; } }
                    if let Some(max) = range.max { if m > max { return None; } }
                }
                let opening = entry.opening();
                if !filter_clone.matches_opening(opening) { return None; }
                if query_clone.white_elo.is_some() || query_clone.black_elo.is_some() || query_clone.rating_diff.is_some() {
                    let tags = self.tags_for(idx as usize)?;
                    if !filter_clone.matches(&tags, 0, opening) { return None; }
                    let key = sort_key(params.sort, idx, &tags, 0, opening);
                    return Some((key, idx));
                }
                let tags = self.tags_for(idx as usize)?;
                let key = sort_key(params.sort, idx, &tags, 0, opening);
                Some((key, idx))
            }).collect();
        }

        let total = if params.include_total {
            keyed.len() as u64
        } else {
            0
        };

        // Partial sort for window — O(N) avg vs O(N log N)
        let start = (params.offset as usize).min(keyed.len());
        let end = start.saturating_add(params.limit as usize).min(keyed.len());
        if keyed.is_empty() || start >= keyed.len() {
            return (total, Vec::new());
        }
        let descending = params.descending;
        let cmp = |a: &(SortKey, u32), b: &(SortKey, u32)| {
            let ord = a.0.cmp(&b.0);
            let ord = if descending { ord.reverse() } else { ord };
            ord.then_with(|| a.1.cmp(&b.1))
        };
        // If we need only first window, use select_nth
        if end < keyed.len() {
            keyed.select_nth_unstable_by(end - 1, cmp);
            // Also need to ensure slice [start..end] is sorted, and [0..start] not needed for page
            // For offset >0, we need to select start as well
            if start > 0 {
                // Partition so [0..start) are smaller than [start..end)
                // Use select_nth for start
                keyed[..end].select_nth_unstable_by(start, cmp);
                keyed[start..end].sort_unstable_by(cmp);
            } else {
                keyed[..end].sort_unstable_by(cmp);
            }
        } else {
            keyed.sort_unstable_by(cmp);
        }

        let games = keyed[start..end]
            .iter()
            .map(|&(_, idx)| self.listed_game(idx as usize).unwrap())
            .collect();

        (total, games)
    }
}
