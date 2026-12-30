//! Telling players and games apart.
//!
//! Databases merged from several sources hold the same player as
//! "Carlsen, Magnus" and "Carlsen,M", and the same game twice. FIDE ids
//! settle the first problem where they exist; names fill the gaps.

use std::collections::{BTreeSet, HashMap, HashSet};

use super::{TournamentGame, day_number, fold_words, parse_round};
use crate::types::GameResult;

/// Who played in each game, as dense player numbers.
pub(super) struct Identities {
    /// `[white, black]` of each game.
    pub sides: Vec<[usize; 2]>,
    pub count: usize,
}

struct Name {
    surname: String,
    given: String,
    fide_ids: BTreeSet<u32>,
}

/// Union-find with path halving.
struct Sets(Vec<usize>);

impl Sets {
    fn find(&mut self, mut x: usize) -> usize {
        while self.0[x] != x {
            self.0[x] = self.0[self.0[x]];
            x = self.0[x];
        }
        x
    }

    fn join(&mut self, a: usize, b: usize) {
        let (a, b) = (self.find(a), self.find(b));
        self.0[a] = b;
    }
}

pub(super) fn identify(games: &[TournamentGame]) -> Identities {
    let mut names: Vec<Name> = Vec::new();
    let mut name_of: HashMap<(String, String), usize> = HashMap::new();
    let mut spelled: HashMap<&str, usize> = HashMap::new();
    let mut sides = Vec::with_capacity(games.len());
    for game in games {
        sides.push([&game.white, &game.black].map(|side| {
            let name = *spelled.entry(side.name.as_str()).or_insert_with(|| {
                let (surname, given) = side.name.split_once(',').unwrap_or((&side.name, ""));
                let key = (fold_words(surname), fold_words(given));
                *name_of.entry(key.clone()).or_insert_with(|| {
                    names.push(Name {
                        surname: key.0,
                        given: key.1,
                        fide_ids: BTreeSet::new(),
                    });
                    names.len() - 1
                })
            });
            names[name].fide_ids.extend(side.fide_id);
            (name, side.fide_id)
        }));
    }

    // Names come first in the sets, then FIDE ids. A name used with several
    // ids belongs to several people, so it is tied to none of them.
    let mut fide_nodes: HashMap<u32, usize> = HashMap::new();
    for name in &names {
        for &id in &name.fide_ids {
            let next = names.len() + fide_nodes.len();
            fide_nodes.entry(id).or_insert(next);
        }
    }
    let mut sets = Sets((0..names.len() + fide_nodes.len()).collect());
    for (index, name) in names.iter().enumerate() {
        if let (1, Some(id)) = (name.fide_ids.len(), name.fide_ids.first()) {
            sets.join(index, fide_nodes[id]);
        }
    }
    let node = |(name, id): (usize, Option<u32>)| id.map_or(name, |id| fide_nodes[&id]);
    join_abbreviations(&names, &mut sets, sides.iter().map(|side| side.map(node)));
    let nodes: Vec<[usize; 2]> = sides.iter().map(|side| side.map(node)).collect();
    join_by_copies(games, &nodes, &mut sets);

    let mut numbers: HashMap<usize, usize> = HashMap::new();
    let sides = nodes
        .into_iter()
        .map(|side| {
            side.map(|player| {
                let root = sets.find(player);
                let next = numbers.len();
                *numbers.entry(root).or_insert(next)
            })
        })
        .collect();
    Identities {
        sides,
        count: numbers.len(),
    }
}

/// Joins "Carlsen,M" with "Carlsen, Magnus" when only one player of the
/// tournament fits, unless the two have different FIDE ids or met.
fn join_abbreviations(names: &[Name], sets: &mut Sets, met: impl Iterator<Item = [usize; 2]>) {
    let met: HashSet<[usize; 2]> = met
        .map(|side| {
            let [a, b] = side.map(|player| sets.find(player));
            [a.min(b), a.max(b)]
        })
        .collect();
    let mut by_surname: HashMap<&str, Vec<usize>> = HashMap::new();
    for (index, name) in names.iter().enumerate() {
        if !name.surname.is_empty() {
            by_surname.entry(&name.surname).or_default().push(index);
        }
    }
    let mut joins = Vec::new();
    for family in by_surname.values() {
        for &short in family {
            let mut full: Vec<usize> = family
                .iter()
                .copied()
                .filter(|&long| {
                    names[long].given.len() > names[short].given.len()
                        && names[long].given.starts_with(&names[short].given)
                })
                .collect();
            // "M" and "Mag" both abbreviate the one "Magnus".
            let longest: Vec<usize> = full
                .iter()
                .copied()
                .filter(|&a| {
                    !full.iter().any(|&b| {
                        names[b].given.len() > names[a].given.len()
                            && names[b].given.starts_with(&names[a].given)
                    })
                })
                .collect();
            full.clone_from(&longest);
            let mut people: Vec<usize> = full.iter().map(|&name| sets.find(name)).collect();
            people.sort_unstable();
            people.dedup();
            let [person] = people[..] else { continue };
            let ids = |name: usize| &names[name].fide_ids;
            if full.iter().any(|&long| {
                !ids(long).is_empty() && !ids(short).is_empty() && ids(long) != ids(short)
            }) {
                continue;
            }
            let own = sets.find(short);
            if !met.contains(&[own.min(person), own.max(person)]) {
                joins.push((short, person));
            }
        }
    }
    for (short, person) in joins {
        sets.join(short, person);
    }
}

/// Joins two names under which one game was stored twice: the same player
/// meeting both in one round, with the same colour, result and length. That
/// finds transliterations, married names and wrongly expanded initials. The
/// two must not have played different games in any other round.
fn join_by_copies(games: &[TournamentGame], nodes: &[[usize; 2]], sets: &mut Sets) {
    /// Shorter games are too often alike by chance.
    const MIN_MOVES: u32 = 20;
    type Played = (usize, u32, GameResult);
    let mut met = HashSet::new();
    let mut opponents: HashMap<(usize, u32, i64, Played), Vec<usize>> = HashMap::new();
    let mut played: HashMap<usize, HashMap<(u32, i64), HashSet<Played>>> = HashMap::new();
    for (game, side) in games.iter().zip(nodes) {
        let side = side.map(|player| sets.find(player));
        met.insert([side[0].min(side[1]), side[0].max(side[1])]);
        let (Some(round), Some(day)) = (
            parse_round(game.round.as_deref()).major,
            day_number(game.date),
        ) else {
            continue;
        };
        for colour in 0..2 {
            let own = (colour, game.moves, game.result);
            played
                .entry(side[colour])
                .or_default()
                .entry((round, day))
                .or_default()
                .insert(own);
            if game.moves >= MIN_MOVES {
                let key = (side[1 - colour], round, day, own);
                opponents.entry(key).or_default().push(side[colour]);
            }
        }
    }
    let mut pairs: Vec<[usize; 2]> = opponents
        .into_values()
        .flat_map(|mut names| {
            names.sort_unstable();
            names.dedup();
            names
                .windows(2)
                .map(|pair| [pair[0], pair[1]])
                .collect::<Vec<_>>()
        })
        .collect();
    pairs.sort_unstable();
    pairs.dedup();
    for pair in pairs {
        let consistent = played[&pair[0]].iter().all(|(when, games)| {
            played[&pair[1]]
                .get(when)
                .is_none_or(|others| !games.is_disjoint(others))
        });
        if consistent && !met.contains(&pair) {
            sets.join(pair[0], pair[1]);
        }
    }
}

/// Drops copies of the same game, returning the kept games in playing order
/// and the number dropped. The best-documented copy stays and takes over
/// what only the others know; if one of them is the seed, it takes that id.
pub(super) fn drop_copies(games: Vec<TournamentGame>, seed: u32) -> (Vec<TournamentGame>, u32) {
    let ids = identify(&games);
    let mut by_pair: HashMap<[usize; 2], Vec<TournamentGame>> = HashMap::new();
    for (game, side) in games.into_iter().zip(&ids.sides) {
        by_pair.entry(*side).or_default().push(game);
    }
    let mut dropped = 0;
    let mut kept = Vec::new();
    for (_, mut pair) in by_pair {
        pair.sort_by_key(|game| (std::cmp::Reverse((detail(game), game.moves)), game.id));
        let first = kept.len();
        for game in pair {
            match kept[first..]
                .iter_mut()
                .find(|other| are_copies(other, &game))
            {
                Some(other) => {
                    fill_in(other, game, seed);
                    dropped += 1;
                }
                None => kept.push(game),
            }
        }
    }
    kept.sort_by_key(|game| {
        let round = parse_round(game.round.as_deref());
        (day_number(game.date), round.major, round.minor, game.id)
    });
    (kept, dropped)
}

/// How much of the metadata that matters here a game carries.
fn detail(game: &TournamentGame) -> u32 {
    let round = parse_round(game.round.as_deref());
    [
        game.result != GameResult::Unknown,
        round.major.is_some(),
        round.minor.is_some(),
        day_number(game.date).is_some(),
        game.white.team.is_some() && game.black.team.is_some(),
        game.white.fide_id.is_some(),
        game.black.fide_id.is_some(),
        game.white.elo.is_some(),
        game.black.elo.is_some(),
    ]
    .into_iter()
    .map(u32::from)
    .sum()
}

/// Whether two games of the same players with the same colours are one.
/// Rematches are common, so everything both sides know must agree.
fn are_copies(a: &TournamentGame, b: &TournamentGame) -> bool {
    fn agree<T: PartialEq>(a: Option<T>, b: Option<T>) -> Option<bool> {
        Some(a? == b?)
    }
    let same_result =
        a.result == b.result || a.result == GameResult::Unknown || b.result == GameResult::Unknown;
    if !same_result {
        return false;
    }
    let (ra, rb) = (
        parse_round(a.round.as_deref()),
        parse_round(b.round.as_deref()),
    );
    // Sources disagree by a day over games around midnight.
    let same_day = day_number(a.date)
        .zip(day_number(b.date))
        .map(|(a, b)| (a - b).abs() <= 1);
    let evidence = [
        agree(ra.major, rb.major),
        agree(ra.minor, rb.minor),
        same_day,
    ];
    if evidence.contains(&Some(false)) {
        return false;
    }
    // One of the copies may be cut short, which takes full agreement to
    // tell from a rematch.
    if a.moves != b.moves {
        return evidence == [Some(true); 3];
    }
    // With no round or day to compare, an equal length has to do, which
    // means nothing for forfeits and agreed draws after a few moves.
    evidence.contains(&Some(true)) || a.moves > 6
}

fn fill_in(kept: &mut TournamentGame, copy: TournamentGame, seed: u32) {
    if copy.id == seed {
        kept.id = seed;
    }
    if kept.result == GameResult::Unknown {
        kept.result = copy.result;
    }
    if day_number(kept.date).is_none() && day_number(copy.date).is_some() {
        kept.date = copy.date;
    }
    if parse_round(kept.round.as_deref()).major.is_none() {
        kept.round = copy.round.or(kept.round.take());
    }
    kept.board = kept.board.or(copy.board);
    kept.declared = kept.declared.or(copy.declared);
    for (kept, copy) in [(&mut kept.white, copy.white), (&mut kept.black, copy.black)] {
        kept.elo = kept.elo.or(copy.elo);
        kept.fide_id = kept.fide_id.or(copy.fide_id);
        kept.team = kept.team.take().or(copy.team);
    }
}
