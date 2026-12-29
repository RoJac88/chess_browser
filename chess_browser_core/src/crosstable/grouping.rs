//! Finding the seed's tournament among the candidate games.
//!
//! An event name alone is not enough: "Wch U20" covers sixty years, "It
//! Open" hundreds of unrelated opens. Nor can the site or the date settle
//! it, since a league plays one season in many towns with weeks between
//! rounds. So the candidates are first split into blocks that agree on
//! site, start date and time, and then the seed's block absorbs others that
//! overlap it in time and share its players or teams.

use std::collections::{BTreeMap, HashMap, HashSet};

use super::{TournamentGame, day_number, fold_words, is_unnamed, players};

/// Longest pause within a tournament, in days. Leagues rest for weeks at a
/// time; yearly events are at least ten months apart.
const MAX_PAUSE: i64 = 75;
/// The same between blocks with one start date, which only pauses like the
/// one of the 2020 season separate.
const MAX_PAUSE_SAME_START: i64 = 400;
/// Longest pause in an event without a name, where place and time are all
/// there is to go by.
const MAX_PAUSE_UNNAMED: i64 = 3;
/// Share of the smaller block's players that must also be in the other one.
const MIN_SHARED_PLAYERS: f64 = 0.3;
const MIN_SHARED_TEAMS: f64 = 0.5;

struct Block {
    games: Vec<usize>,
    site: String,
    start: Option<String>,
    span: Option<(i64, i64)>,
    years: HashSet<Option<u16>>,
    players: HashSet<usize>,
    teams: HashSet<String>,
}

/// Returns the games of the seed's tournament, always including the seed.
pub(super) fn tournament_of(
    seed: &TournamentGame,
    mut candidates: Vec<TournamentGame>,
) -> Vec<TournamentGame> {
    if !candidates.iter().any(|game| game.id == seed.id) {
        candidates.push(seed.clone());
    }
    let ids = players::identify(&candidates);
    let keep = if is_unnamed(&seed.event) {
        unnamed_group(seed, &candidates, &ids)
    } else {
        named_group(seed, &candidates, &ids)
    };
    let keep: HashSet<usize> = keep.into_iter().collect();
    candidates
        .into_iter()
        .enumerate()
        .filter_map(|(index, game)| keep.contains(&index).then_some(game))
        .collect()
}

fn named_group(
    seed: &TournamentGame,
    games: &[TournamentGame],
    ids: &players::Identities,
) -> Vec<usize> {
    let mut blocks = split(games, ids);
    let at = blocks
        .iter()
        .position(|block| block.games.iter().any(|&g| games[g].id == seed.id))
        .expect("the seed is among the candidates");
    let mut group = blocks.swap_remove(at);
    // Each absorbed block can connect further ones, so go again until
    // nothing changes.
    loop {
        let before = blocks.len();
        blocks.retain_mut(|block| {
            let joined = belongs(&group, block);
            if joined {
                absorb(&mut group, block);
            }
            !joined
        });
        if blocks.len() == before {
            return group.games;
        }
    }
}

/// Splits the games by site and start date, and then wherever play paused
/// for too long.
fn split(games: &[TournamentGame], ids: &players::Identities) -> Vec<Block> {
    // Ordered, so that equal inputs give equal tables.
    let mut by_place: BTreeMap<(String, Option<&str>), Vec<usize>> = BTreeMap::new();
    for (index, game) in games.iter().enumerate() {
        by_place
            .entry((site_key(&game.site), game.event_date.as_deref()))
            .or_default()
            .push(index);
    }
    let mut blocks = Vec::new();
    for ((site, start), members) in by_place {
        let mut dated: Vec<(i64, usize)> = Vec::new();
        let mut undated: BTreeMap<Option<u16>, Vec<usize>> = BTreeMap::new();
        for index in members {
            match day_number(games[index].date) {
                Some(day) => dated.push((day, index)),
                None => undated
                    .entry(games[index].date.and_then(|date| date.year))
                    .or_default()
                    .push(index),
            }
        }
        dated.sort_unstable();
        let mut runs: Vec<Vec<usize>> = Vec::new();
        let mut last = None;
        for (day, index) in dated {
            if last.is_none_or(|last| day - last > MAX_PAUSE) {
                runs.push(Vec::new());
            }
            last = Some(day);
            runs.last_mut().expect("just pushed").push(index);
        }
        // Games known only by their year join that year's run when there is
        // exactly one, and otherwise stand for the year themselves.
        let dated_runs = runs.len();
        for (year, members) in undated {
            let mut same_year = (0..dated_runs).filter(|&run| {
                runs[run]
                    .iter()
                    .any(|&index| games[index].date.and_then(|date| date.year) == year)
            });
            match (same_year.next(), same_year.next()) {
                (Some(run), None) => runs[run].extend(members),
                _ => runs.push(members),
            }
        }
        blocks.extend(
            runs.into_iter()
                .map(|run| block(games, ids, run, site.clone(), start.map(str::to_string))),
        );
    }
    blocks
}

fn block(
    games: &[TournamentGame],
    ids: &players::Identities,
    members: Vec<usize>,
    site: String,
    start: Option<String>,
) -> Block {
    let days = || members.iter().filter_map(|&g| day_number(games[g].date));
    Block {
        site,
        start,
        span: days().min().zip(days().max()),
        years: members
            .iter()
            .map(|&g| games[g].date.and_then(|date| date.year))
            .collect(),
        players: members.iter().flat_map(|&g| ids.sides[g]).collect(),
        teams: members
            .iter()
            .flat_map(|&g| [&games[g].white.team, &games[g].black.team])
            .flatten()
            .cloned()
            .collect(),
        games: members,
    }
}

fn belongs(group: &Block, block: &Block) -> bool {
    let same_start = match (&group.start, &block.start) {
        (Some(a), Some(b)) if a != b => return false,
        (Some(_), Some(_)) => true,
        _ => false,
    };
    let max_pause = if same_start {
        MAX_PAUSE_SAME_START
    } else {
        MAX_PAUSE
    };
    let near = match (group.span, block.span) {
        (Some(a), Some(b)) => a.0 - b.1 <= max_pause && b.0 - a.1 <= max_pause,
        _ => !group.years.is_disjoint(&block.years),
    };
    if !near {
        return false;
    }
    let players = shared(&group.players, &block.players);
    // A site that names no place can't contradict one that does.
    let same_site = group.site == block.site || group.site.is_empty() || block.site.is_empty();
    players >= MIN_SHARED_PLAYERS
        || shared(&group.teams, &block.teams) >= MIN_SHARED_TEAMS
        || (same_site && (players > 0.0 || same_start))
}

/// The share of the smaller set that is in both; 0 when either is empty.
fn shared<T: Eq + std::hash::Hash>(a: &HashSet<T>, b: &HashSet<T>) -> f64 {
    let smaller = a.len().min(b.len());
    if smaller == 0 {
        return 0.0;
    }
    a.intersection(b).count() as f64 / smaller as f64
}

fn absorb(group: &mut Block, block: &mut Block) {
    group.games.append(&mut block.games);
    group.years.extend(block.years.drain());
    group.players.extend(block.players.drain());
    group.teams.extend(block.teams.drain());
    group.start = group.start.take().or(block.start.take());
    if group.site.is_empty() {
        group.site = std::mem::take(&mut block.site);
    }
    group.span = match (group.span, block.span) {
        (Some(a), Some(b)) => Some((a.0.min(b.0), a.1.max(b.1))),
        (a, b) => a.or(b),
    };
}

/// A comparable site: empty when it names no place, as with the links that
/// online sources put there, which differ in every game.
fn site_key(site: &str) -> String {
    if site.contains("://") {
        return String::new();
    }
    fold_words(site)
}

/// Without a name, only games linked to the seed by a chain of common
/// opponents over consecutive days are taken: large archives file thousands
/// of unrelated games under one country.
fn unnamed_group(
    seed: &TournamentGame,
    games: &[TournamentGame],
    ids: &players::Identities,
) -> Vec<usize> {
    let seed_at = games
        .iter()
        .position(|game| game.id == seed.id)
        .expect("the seed is among the candidates");
    let Some(seed_day) = day_number(seed.date) else {
        return vec![seed_at];
    };
    let mut days: Vec<i64> = games
        .iter()
        .filter_map(|game| day_number(game.date))
        .collect();
    days.sort_unstable();
    days.dedup();
    let at = days.binary_search(&seed_day).expect("the seed is dated");
    let run = |steps: &mut dyn Iterator<Item = &i64>| {
        let mut end = seed_day;
        for &day in steps {
            if (day - end).abs() > MAX_PAUSE_UNNAMED {
                break;
            }
            end = day;
        }
        end
    };
    let from = run(&mut days[..at].iter().rev());
    let to = run(&mut days[at..].iter());

    let members: Vec<usize> = (0..games.len())
        .filter(|&g| day_number(games[g].date).is_some_and(|day| (from..=to).contains(&day)))
        .collect();
    let mut games_of: HashMap<usize, Vec<usize>> = HashMap::new();
    for &g in &members {
        for player in ids.sides[g] {
            games_of.entry(player).or_default().push(g);
        }
    }
    let mut taken = HashSet::from([seed_at]);
    let mut queue = vec![seed_at];
    while let Some(g) = queue.pop() {
        for player in ids.sides[g] {
            // Removing the list visits each player's games only once.
            for next in games_of.remove(&player).unwrap_or_default() {
                if taken.insert(next) {
                    queue.push(next);
                }
            }
        }
    }
    taken.into_iter().collect()
}
