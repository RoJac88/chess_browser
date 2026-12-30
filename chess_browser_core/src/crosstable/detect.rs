//! Recognizing a tournament's format from who played whom.
//!
//! Each format leaves its mark on the graph of encounters. In a round robin
//! nearly every pair met. In a knockout the losers are gone, so the graph
//! is almost a tree. In a Scheveningen it splits into two sides that only
//! met each other, and in a Swiss everyone has one new opponent per round.
//! The thresholds leave room for missing games; they were tuned on the
//! tournaments with an `EventType` tag in a database of ten million games.

use std::collections::{HashMap, HashSet};

use super::TournamentFormat;

/// One game between two players or, in a team event, one match between two
/// teams. The sides are numbered from zero.
#[derive(Debug, Clone, Copy)]
pub(super) struct Meeting {
    pub sides: [usize; 2],
    pub points: [f64; 2],
    pub round: Option<u32>,
    /// Sorts meetings by when they were played.
    pub order: (i64, u32),
}

#[derive(Debug, PartialEq)]
pub(super) struct Detected {
    pub format: TournamentFormat,
    /// The groups of a [`TournamentFormat::Groups`] or the two sides of a
    /// [`TournamentFormat::Scheveningen`], otherwise empty.
    pub parts: Vec<Vec<usize>>,
}

/// All games between two players; `a < b`.
struct Pair {
    a: usize,
    b: usize,
    games: usize,
    /// By how much `a` outscored `b`.
    lead: f64,
    rounds: HashSet<u32>,
    first: (i64, u32),
    last: (i64, u32),
}

/// Fills up to this many players still make a declared round robin with
/// games missing.
const MAX_DECLARED_ROUND_ROBIN: usize = 24;
/// Up to this size, a half-played table with one opponent per round is
/// rather a running round robin than a Swiss.
const MAX_RUNNING_ROUND_ROBIN: usize = 16;

pub(super) fn detect(
    players: usize,
    games: &[Meeting],
    declared: Option<TournamentFormat>,
) -> Detected {
    use TournamentFormat::*;
    let plain = |format| Detected {
        format,
        parts: Vec::new(),
    };
    let pairs = pairs_of(games);
    if players == 2 {
        // One or two games are as likely what a database has of an open.
        return plain(match (games.len(), declared) {
            (1 | 2, Some(declared)) => declared,
            (1, None) => Unknown,
            _ => Match,
        });
    }
    if players < 3 || pairs.len() < 2 {
        return plain(Unknown);
    }

    let met = pairs.len() as f64;
    let completeness = met / (players * (players - 1) / 2) as f64;
    let mut counts: Vec<usize> = pairs.iter().map(|pair| pair.games).collect();
    counts.sort_unstable();
    let usual_games = counts[counts.len() / 2];
    let mut degree = vec![0usize; players];
    for pair in &pairs {
        degree[pair.a] += 1;
        degree[pair.b] += 1;
    }
    let groups = connected(players, &pairs);
    // Encounters beyond those a tree needs: 0 or 1 in a knockout, where only
    // the match for third place adds one.
    let extra = pairs.len() + groups.len() - players;
    let rounds = Rounds::new(games);

    // Four players, two semi-finals, the final and the match for third
    // place: everyone met two of the others.
    if players == 4 && pairs.len() == 4 && degree.iter().all(|&d| d == 2) {
        return plain(Knockout);
    }
    if is_placement_knockout(players, pairs.len(), usual_games, &rounds) {
        return plain(Knockout);
    }
    if completeness >= 0.75 && !(players <= 4 && extra <= 1 && completeness < 1.0) {
        return plain(RoundRobin);
    }
    if is_knockout(
        players,
        &pairs,
        usual_games,
        &degree,
        groups.len(),
        extra,
        &rounds,
    ) {
        return plain(Knockout);
    }
    if groups.len() == 1
        && let Some(sides) = two_sides(players, &pairs)
        && sides.iter().all(|side| side.len() >= 3)
        && met / (sides[0].len() * sides[1].len()) as f64 >= 0.75
    {
        return Detected {
            format: Scheveningen,
            parts: sides.into(),
        };
    }
    if groups.len() >= 2 && are_round_robins(players, &groups, &pairs) {
        return Detected {
            format: Groups,
            parts: groups,
        };
    }

    let declared_round_robin = declared == Some(RoundRobin);
    if rounds.known >= 0.9 && rounds.count >= 3 {
        let rematches = pairs.iter().filter(|pair| pair.rounds.len() > 1).count() as f64 / met;
        let running_round_robin = completeness >= 0.5
            && rounds.one_opponent >= 0.75
            && rematches <= 0.1
            && rounds.count + 2 >= players;
        if players <= MAX_RUNNING_ROUND_ROBIN && (running_round_robin || declared_round_robin) {
            return plain(RoundRobin);
        }
        // Blitz events pair everyone for two games and may number each.
        let double_games = rounds.one_opponent >= 0.95
            && rematches >= 0.6
            && usual_games == 2
            && players >= 8
            && players * 2 > rounds.count;
        // Fewer games than this are fragments, which fit any format.
        let enough = pairs.len() >= players;
        let single_games =
            enough && rounds.one_opponent >= 0.85 && rematches <= 0.08 && players > rounds.count;
        if single_games || double_games {
            return plain(Swiss);
        }
    }
    match declared {
        Some(Swiss) if rounds.known >= 0.5 && players > rounds.count => plain(Swiss),
        Some(RoundRobin) if players <= MAX_DECLARED_ROUND_ROBIN => plain(RoundRobin),
        Some(Knockout) => plain(Knockout),
        _ => plain(Unknown),
    }
}

fn pairs_of(games: &[Meeting]) -> Vec<Pair> {
    let mut index: HashMap<(usize, usize), usize> = HashMap::new();
    let mut pairs: Vec<Pair> = Vec::new();
    for game in games {
        let [white, black] = game.sides;
        let (a, b) = (white.min(black), white.max(black));
        let at = *index.entry((a, b)).or_insert_with(|| {
            pairs.push(Pair {
                a,
                b,
                games: 0,
                lead: 0.0,
                rounds: HashSet::new(),
                first: game.order,
                last: game.order,
            });
            pairs.len() - 1
        });
        let pair = &mut pairs[at];
        pair.games += 1;
        let lead = game.points[0] - game.points[1];
        pair.lead += if white == a { lead } else { -lead };
        pair.rounds.extend(game.round);
        pair.first = pair.first.min(game.order);
        pair.last = pair.last.max(game.order);
    }
    pairs
}

/// What the round tags say.
struct Rounds {
    /// Share of the games with a round number.
    known: f64,
    /// Number of different rounds.
    count: usize,
    /// Share of all (player, round) appearances against a single opponent.
    one_opponent: f64,
}

impl Rounds {
    fn new(games: &[Meeting]) -> Self {
        let mut opponents: HashMap<(usize, u32), HashSet<usize>> = HashMap::new();
        let mut rounds = HashSet::new();
        let mut known = 0;
        for game in games {
            let Some(round) = game.round else { continue };
            known += 1;
            rounds.insert(round);
            let [white, black] = game.sides;
            opponents.entry((white, round)).or_default().insert(black);
            opponents.entry((black, round)).or_default().insert(white);
        }
        let single = opponents.values().filter(|set| set.len() == 1).count();
        Self {
            known: known as f64 / games.len().max(1) as f64,
            count: rounds.len(),
            one_opponent: single as f64 / opponents.len().max(1) as f64,
        }
    }
}

/// A knockout where the losers play on for places: nobody leaves, but the
/// field is a power of two that is through after exactly that many rounds
/// of mini-matches.
fn is_placement_knockout(
    players: usize,
    pairs: usize,
    usual_games: usize,
    rounds: &Rounds,
) -> bool {
    if !matches!(players, 8 | 16 | 32) || usual_games < 2 || rounds.one_opponent < 0.95 {
        return false;
    }
    let full = players / 2 * rounds.count;
    rounds.count == players.ilog2() as usize && pairs <= full && pairs * 5 > full * 4
}

fn is_knockout(
    players: usize,
    pairs: &[Pair],
    usual_games: usize,
    degree: &[usize],
    groups: usize,
    extra: usize,
    rounds: &Rounds,
) -> bool {
    // Two mini-matches in a row, as in a tie-break of three.
    if players == 3 && pairs.len() == 2 {
        let in_turn = pairs[0].last < pairs[1].first || pairs[1].last < pairs[0].first;
        return usual_games >= 2 && in_turn;
    }
    if players < 4 || pairs.len() < 3 || (rounds.count > 0 && rounds.one_opponent < 0.9) {
        return false;
    }
    // One player against all the others is a simultaneous display.
    let stages = players.next_power_of_two().ilog2() as usize;
    if degree.iter().any(|&met| met > stages) && (usual_games == 1 || rounds.count == 0) {
        return false;
    }
    let mut later: Vec<Vec<usize>> = vec![Vec::new(); players];
    for (index, pair) in pairs.iter().enumerate() {
        later[pair.a].push(index);
        later[pair.b].push(index);
    }
    let mut decided = 0usize;
    // The next pairings of losers who played on.
    let mut losers_next: Vec<usize> = Vec::new();
    for pair in pairs {
        if pair.lead == 0.0 {
            continue;
        }
        let loser = if pair.lead > 0.0 { pair.b } else { pair.a };
        decided += 1;
        losers_next.extend(
            later[loser]
                .iter()
                .find(|&&other| pairs[other].first > pair.last),
        );
    }
    if decided == 0 {
        return false;
    }
    let share = (decided - losers_next.len()) as f64 / decided as f64;
    let one_match = degree.iter().filter(|&&d| d == 1).count() as f64 / players as f64;
    if one_match < 0.3 {
        return false;
    }
    if usual_games >= 2 {
        share >= 0.6
            && extra as f64 <= (pairs.len() as f64 * 0.12).max(1.0)
            // Before the last stages the winners haven't met yet.
            && groups <= (players / 4).max(1)
    } else {
        // Single games leave the same trace as the few games that survive
        // from an open, so nothing may be out of place. Only a match for
        // third place lets the beaten semi-finalists play on, one of whom may
        // have gone out after a draw.
        let drawn_before = |at: usize| {
            let Pair { a, b, first, .. } = pairs[at];
            let mut before = later[a].iter().chain(&later[b]).map(|&other| &pairs[other]);
            before.any(|pair| pair.lead == 0.0 && pair.last < first)
        };
        let third_place = match losers_next[..] {
            [a, b] => a == b,
            [a] => extra == 1 && drawn_before(a),
            _ => false,
        };
        (share >= 0.95 || third_place) && extra <= 1 && groups == 1
    }
}

/// The connected parts of the graph, each sorted.
fn connected(players: usize, pairs: &[Pair]) -> Vec<Vec<usize>> {
    let neighbours = neighbours(players, pairs);
    let mut seen = vec![false; players];
    let mut parts = Vec::new();
    for start in 0..players {
        if std::mem::replace(&mut seen[start], true) {
            continue;
        }
        let mut part = vec![start];
        let mut at = 0;
        while at < part.len() {
            for &next in &neighbours[part[at]] {
                if !std::mem::replace(&mut seen[next], true) {
                    part.push(next);
                }
            }
            at += 1;
        }
        part.sort_unstable();
        parts.push(part);
    }
    parts
}

fn neighbours(players: usize, pairs: &[Pair]) -> Vec<Vec<usize>> {
    let mut neighbours = vec![Vec::new(); players];
    for pair in pairs {
        neighbours[pair.a].push(pair.b);
        neighbours[pair.b].push(pair.a);
    }
    neighbours
}

/// Splits a connected graph into two sides that only met each other.
fn two_sides(players: usize, pairs: &[Pair]) -> Option<[Vec<usize>; 2]> {
    let neighbours = neighbours(players, pairs);
    let mut side = vec![None; players];
    side[0] = Some(0usize);
    let mut queue = vec![0];
    while let Some(player) = queue.pop() {
        let other = 1 - side[player].expect("queued players have a side");
        for &next in &neighbours[player] {
            match side[next] {
                None => {
                    side[next] = Some(other);
                    queue.push(next);
                }
                Some(s) if s != other => return None,
                Some(_) => {}
            }
        }
    }
    let of = |s| (0..players).filter(|&p| side[p] == Some(s)).collect();
    Some([of(0), of(1)])
}

fn are_round_robins(players: usize, groups: &[Vec<usize>], pairs: &[Pair]) -> bool {
    let mut group_of = vec![0; players];
    for (index, group) in groups.iter().enumerate() {
        for &player in group {
            group_of[player] = index;
        }
    }
    let mut met = vec![0usize; groups.len()];
    for pair in pairs {
        met[group_of[pair.a]] += 1;
    }
    let complete: usize = groups
        .iter()
        .zip(met)
        .filter(|(group, met)| *met as f64 >= 0.75 * (group.len() * (group.len() - 1) / 2) as f64)
        .map(|(group, _)| group.len())
        .sum();
    groups.iter().all(|group| group.len() >= 3) && complete as f64 >= 0.8 * players as f64
}
