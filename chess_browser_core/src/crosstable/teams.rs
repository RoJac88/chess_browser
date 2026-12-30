//! Finding the team matches among a tournament's games.
//!
//! The teams come from the players' team tags alone. Which games make up a
//! match comes from the round where rounds count matches, and from the day
//! where they don't: some leagues number the rounds within each match.
//!
//! The tags have mistakes that would each make up a match: a team under two
//! names, a player listed for the wrong club. That a team plays one match
//! per round is what gives them away.

use std::collections::{BTreeMap, HashMap, HashSet};

use super::table::{Seated, white_score};
use super::{day_number, fold_words, parse_round};

/// A pause this long, in days, separates two matches of the same teams.
const MAX_PAUSE: i64 = 1;

pub(super) struct TeamEvent {
    pub names: Vec<String>,
    /// In playing order.
    pub matches: Vec<TeamMatch>,
    /// Each team's players, about in board order.
    pub lineups: Vec<Vec<usize>>,
}

pub(super) struct TeamMatch {
    /// Indexes into [`TeamEvent::names`].
    pub sides: [usize; 2],
    /// Board points.
    pub points: [f64; 2],
    /// The round, or without usable round tags how many matches in this one
    /// comes for its teams.
    pub round: u32,
    /// Indexes into the games, by board.
    pub games: Vec<usize>,
    pub order: (i64, u32),
    /// Whether any of the games has a result.
    pub scored: bool,
}

#[derive(Default)]
pub(super) struct Standing {
    pub wins: u32,
    pub draws: u32,
    pub losses: u32,
    pub board_points: f64,
    /// The Sonneborn-Berger of Olympiads: the board points against each
    /// opponent times that team's match points, leaving out the opponent
    /// with the fewest.
    pub sonneborn_berger: f64,
}

impl Standing {
    pub fn match_points(&self) -> u32 {
        2 * self.wins + self.draws
    }
}

/// A game between two teams.
struct Board {
    game: usize,
    /// White, Black.
    players: [usize; 2],
    teams: [usize; 2],
    /// Whether the game names both teams itself.
    tagged: bool,
    round: Option<u32>,
    day: Option<i64>,
}

/// Returns the matches if the games are team matches: nearly all name two
/// different teams, and those teams meet on several boards at a time.
pub(super) fn team_event(games: &[Seated]) -> Option<TeamEvent> {
    let named = games
        .iter()
        .filter(|(game, _)| game.white.team.is_some() && game.black.team.is_some())
        .count();
    if named == 0 || named * 5 < games.len() * 4 {
        return None;
    }
    let (names, mut boards) = identify(games);
    if boards.iter().filter(|board| board.tagged).count() * 20 < named * 19 {
        return None;
    }
    join_renamed(names.len(), &mut boards);
    let by_round = rounds_are_matches(&boards);
    if by_round {
        settle_strays(&mut boards);
    }
    keep_tagged_matches(&mut boards, by_round);
    let names = renumber(names, &mut boards);

    let matches = matches_of(games, &boards, by_round);
    let mut sizes: Vec<usize> = matches.iter().map(|m| m.games.len()).collect();
    sizes.sort_unstable();
    if sizes.get(sizes.len() / 2).is_none_or(|&size| size < 2) {
        return None;
    }
    let lineups = lineups(names.len(), &boards, &matches);
    Some(TeamEvent {
        names,
        matches,
        lineups,
    })
}

/// Numbers the teams, taking spellings that differ only in case, accents
/// and punctuation as one, and lists the games between different teams. A
/// game that doesn't name a player's team gets the one the player usually
/// plays for.
fn identify(games: &[Seated]) -> (Vec<String>, Vec<Board>) {
    let mut numbers: HashMap<String, usize> = HashMap::new();
    let mut spellings: Vec<BTreeMap<&str, usize>> = Vec::new();
    let mut played: HashMap<usize, BTreeMap<usize, usize>> = HashMap::new();
    let mut teams: Vec<[Option<usize>; 2]> = Vec::with_capacity(games.len());
    for (game, players) in games {
        let mut own = [None; 2];
        for (at, side) in [&game.white, &game.black].into_iter().enumerate() {
            let Some(name) = side.team.as_deref() else {
                continue;
            };
            let next = numbers.len();
            let team = *numbers.entry(fold_words(name)).or_insert(next);
            if team == spellings.len() {
                spellings.push(BTreeMap::new());
            }
            *spellings[team].entry(name).or_default() += 1;
            let of_player = played.entry(players[at]).or_default();
            *of_player.entry(team).or_default() += 1;
            own[at] = Some(team);
        }
        teams.push(own);
    }
    let usual = |player: usize| {
        let teams = played.get(&player)?.iter();
        teams
            .max_by_key(|(_, games)| **games)
            .map(|(team, _)| *team)
    };
    let mut boards = Vec::new();
    for (index, ((game, players), own)) in games.iter().zip(teams).enumerate() {
        let (Some(white), Some(black)) = (
            own[0].or_else(|| usual(players[0])),
            own[1].or_else(|| usual(players[1])),
        ) else {
            continue;
        };
        if white != black {
            boards.push(Board {
                game: index,
                players: *players,
                teams: [white, black],
                tagged: own[0].is_some() && own[1].is_some(),
                round: parse_round(game.round.as_deref()).major,
                day: day_number(game.date),
            });
        }
    }
    let names = spellings.iter().map(|names| {
        let most = names.iter().max_by_key(|(_, games)| **games);
        most.map(|(name, _)| name.to_string()).unwrap_or_default()
    });
    (names.collect(), boards)
}

/// How many boards each team played against each opponent in a round.
type Opponents = HashMap<(usize, u32), BTreeMap<usize, usize>>;

fn opponents(boards: &[Board]) -> Opponents {
    let mut opponents = Opponents::new();
    for board in boards.iter().filter(|board| board.tagged) {
        let Some(round) = board.round else { continue };
        let [a, b] = board.teams;
        for (own, other) in [(a, b), (b, a)] {
            let of_team = opponents.entry((own, round)).or_default();
            *of_team.entry(other).or_default() += 1;
        }
    }
    opponents
}

/// The opponent on most boards, and on how many.
fn main_opponent(opponents: &Opponents, team: usize, round: u32) -> Option<(usize, usize)> {
    let of_team = opponents.get(&(team, round))?.iter();
    of_team
        .max_by_key(|(_, boards)| **boards)
        .map(|(opponent, boards)| (*opponent, *boards))
}

/// Whether the round tags number the matches, so that a team has one
/// opponent in each round, give or take mistakes in the team tags.
fn rounds_are_matches(boards: &[Board]) -> bool {
    let known = boards.iter().filter(|board| board.round.is_some()).count();
    let opponents = opponents(boards);
    let main: usize = opponents
        .keys()
        .filter_map(|&(team, round)| main_opponent(&opponents, team, round))
        .map(|(_, boards)| boards)
        .sum();
    let all: usize = opponents.values().flat_map(BTreeMap::values).sum();
    known * 10 >= boards.len() * 9 && main * 4 >= all * 3
}

/// Joins teams that go by two names. Either the source changed the name
/// along the way, as with "Apeldoorn" and "Apeldoorn 1", and the two share
/// half a squad but never play at the same time. Or it tells players of one
/// team apart, and the two have the same opponent round after round. Teams
/// that fit more than one other stay apart, since "Guildford" may be either
/// of "Guildford 1" and "Guildford 2".
fn join_renamed(teams: usize, boards: &mut [Board]) {
    /// Fewer common players or rounds can be mistakes in single games.
    const MIN_SHARED_PLAYERS: usize = 3;
    const MIN_SHARED_ROUNDS: usize = 2;
    let by_round = rounds_are_matches(boards);
    let opponents = opponents(boards);
    let mut squads = vec![HashSet::new(); teams];
    let mut times = vec![HashSet::new(); teams];
    let mut seats = vec![0usize; teams];
    for board in boards.iter() {
        let time = if by_round {
            board.round.map(i64::from)
        } else {
            board.day
        };
        for (team, player) in board.teams.into_iter().zip(board.players) {
            squads[team].insert(player);
            times[team].insert(time);
            seats[team] += 1;
        }
    }
    let met: HashSet<[usize; 2]> = boards
        .iter()
        .map(|board| {
            [
                board.teams[0].min(board.teams[1]),
                board.teams[0].max(board.teams[1]),
            ]
        })
        .collect();
    let renamed = |a: usize, b: usize| {
        let shared = squads[a].intersection(&squads[b]).count();
        let smaller = squads[a].len().min(squads[b].len());
        shared >= MIN_SHARED_PLAYERS && shared * 2 >= smaller && times[a].is_disjoint(&times[b])
    };
    let split = |a: usize, b: usize| {
        let common: Vec<bool> = times[a]
            .intersection(&times[b])
            .filter_map(|time| u32::try_from((*time)?).ok())
            .filter_map(|round| {
                let (a, _) = main_opponent(&opponents, a, round)?;
                let (b, _) = main_opponent(&opponents, b, round)?;
                Some(a == b)
            })
            .collect();
        let same = common.iter().filter(|&&same| same).count();
        by_round && same >= MIN_SHARED_ROUNDS && same * 3 >= common.len() * 2
    };
    let mut fits: Vec<Vec<usize>> = vec![Vec::new(); teams];
    for a in 0..teams {
        for b in 0..a {
            if !met.contains(&[b, a]) && (renamed(a, b) || split(a, b)) {
                fits[a].push(b);
                fits[b].push(a);
            }
        }
    }
    // The name with more games stays.
    let joined: Vec<usize> = (0..teams)
        .map(|team| match fits[team][..] {
            [other] if fits[other].len() == 1 && (seats[other], team) > (seats[team], other) => {
                other
            }
            _ => team,
        })
        .collect();
    for board in boards {
        board.teams = board.teams.map(|team| joined[team]);
    }
}

/// Deals with boards that would give a team a second match in a round.
/// Where one of the players keeps turning up against the opponents of one
/// other team, that is the player's team. Other such boards are dropped.
fn settle_strays(boards: &mut Vec<Board>) {
    let opponents = opponents(boards);
    // For each stray board, the teams that White or Black would have to
    // play for; `None` for the boards that are fine.
    let strays: Vec<Option<[Option<usize>; 2]>> = boards
        .iter()
        .map(|board| {
            let round = board.round?;
            let [white, black] = board.teams;
            let own = *opponents.get(&(white, round))?.get(&black)?;
            let main = [white, black].map(|team| main_opponent(&opponents, team, round));
            let second =
                |main: Option<(usize, usize)>| main.is_some_and(|(_, most)| own * 2 < most);
            (second(main[0]) || second(main[1])).then(|| {
                let other = |main: Option<(usize, usize)>, not: usize| {
                    main.map(|(team, _)| team).filter(|&team| team != not)
                };
                [other(main[1], white), other(main[0], black)]
            })
        })
        .collect();
    let mut times: HashMap<(usize, usize), usize> = HashMap::new();
    let moves = |board: &Board, stray: &[Option<usize>; 2]| {
        [0, 1].map(|at| stray[at].map(|team| (board.players[at], team)))
    };
    for (board, stray) in boards.iter().zip(&strays) {
        for key in stray.iter().flat_map(|stray| moves(board, stray)).flatten() {
            *times.entry(key).or_default() += 1;
        }
    }
    let mut strays = strays.into_iter();
    boards.retain_mut(|board| {
        let Some(stray) = strays.next().flatten() else {
            return true;
        };
        let [white, black] = moves(board, &stray).map(|key| key.map_or(0, |key| times[&key]));
        let at = usize::from(black > white);
        if white == black || white.max(black) < 2 {
            return false;
        }
        board.teams[at] = stray[at].expect("counted moves have a team");
        board.teams[0] != board.teams[1]
    });
}

/// Drops the games that don't name their teams unless they add to a match
/// known from others: some sources keep another division's games without
/// teams under the same event name.
fn keep_tagged_matches(boards: &mut Vec<Board>, by_round: bool) {
    let key = |board: &Board| {
        let [a, b] = board.teams;
        let time = if by_round {
            board.round.map(i64::from)
        } else {
            board.day
        };
        (a.min(b), a.max(b), time)
    };
    let known: HashSet<_> = boards
        .iter()
        .filter(|board| board.tagged)
        .map(key)
        .collect();
    boards.retain(|board| known.contains(&key(board)));
}

/// Closes the gaps left by joined teams.
fn renumber(names: Vec<String>, boards: &mut [Board]) -> Vec<String> {
    let used: HashSet<usize> = boards.iter().flat_map(|board| board.teams).collect();
    let mut numbers = vec![0; names.len()];
    let mut left = Vec::new();
    for (team, name) in names.into_iter().enumerate() {
        if used.contains(&team) {
            numbers[team] = left.len();
            left.push(name);
        }
    }
    for board in boards {
        board.teams = board.teams.map(|team| numbers[team]);
    }
    left
}

fn matches_of(games: &[Seated], boards: &[Board], by_round: bool) -> Vec<TeamMatch> {
    let mut by_pair: BTreeMap<[usize; 2], Vec<&Board>> = BTreeMap::new();
    for board in boards {
        let [a, b] = board.teams;
        by_pair.entry([a.min(b), a.max(b)]).or_default().push(board);
    }
    let mut matches = Vec::new();
    for (sides, mut boards) in by_pair {
        let when = |board: &Board| match board.round {
            Some(round) if by_round => (Some(round), None),
            _ => (None, board.day),
        };
        boards.sort_by_key(|board| when(board));
        let together = |a: &&Board, b: &&Board| match (when(a), when(b)) {
            ((None, Some(a)), (None, Some(b))) => b - a <= MAX_PAUSE,
            (a, b) => a == b,
        };
        for boards in boards.chunk_by(together) {
            let mut own: Vec<usize> = boards.iter().map(|board| board.game).collect();
            own.sort_by_key(|&index| board_order(games, index));
            let mut points = [0.0; 2];
            let mut scored = false;
            for board in boards {
                let Some(score) = white_score(games[board.game].0.result) else {
                    continue;
                };
                scored = true;
                let white = usize::from(board.teams[0] != sides[0]);
                points[white] += score;
                points[1 - white] += 1.0 - score;
            }
            let day = boards.iter().filter_map(|board| board.day).min();
            let round = boards[0].round.filter(|_| by_round).unwrap_or(0);
            matches.push(TeamMatch {
                sides,
                points,
                round,
                games: own,
                order: (day.unwrap_or(0), round),
                scored,
            });
        }
    }
    matches.sort_by_key(|m| (m.order, m.games.iter().copied().min()));
    // What no tag numbers is counted.
    let mut played: HashMap<usize, u32> = HashMap::new();
    for m in &mut matches {
        if m.round == 0 {
            let before = m.sides.map(|side| played.get(&side).copied().unwrap_or(0));
            m.round = before[0].max(before[1]) + 1;
        }
        for side in m.sides {
            played.insert(side, m.round);
        }
    }
    matches
}

/// Sorts a match's games by board. A round like `5.31` numbers either the
/// match or the board, and `5.4.1` both.
fn board_order(games: &[Seated], index: usize) -> impl Ord + use<> {
    let game = games[index].0;
    let text = game.round.as_deref().unwrap_or_default();
    let numbers: Vec<Option<u32>> = text.split('.').map(|part| part.parse().ok()).collect();
    (numbers, game.board, index)
}

fn lineups(teams: usize, boards: &[Board], matches: &[TeamMatch]) -> Vec<Vec<usize>> {
    let by_game: HashMap<usize, &Board> = boards.iter().map(|board| (board.game, board)).collect();
    // The boards each player sat on: their sum and number.
    let mut seats: Vec<BTreeMap<usize, (usize, usize)>> = vec![BTreeMap::new(); teams];
    for m in matches {
        for (at, game) in m.games.iter().enumerate() {
            let board = by_game[game];
            for (team, player) in board.teams.into_iter().zip(board.players) {
                let seat = seats[team].entry(player).or_default();
                seat.0 += at;
                seat.1 += 1;
            }
        }
    }
    seats
        .into_iter()
        .map(|seats| {
            let mut players: Vec<(usize, (usize, usize))> = seats.into_iter().collect();
            players.sort_by(|(_, a), (_, b)| (a.0 * b.1).cmp(&(b.0 * a.1)).then(b.1.cmp(&a.1)));
            players.into_iter().map(|(player, _)| player).collect()
        })
        .collect()
}

pub(super) fn standings(event: &TeamEvent) -> Vec<Standing> {
    let mut standings: Vec<Standing> = event.names.iter().map(|_| Standing::default()).collect();
    for m in event.matches.iter().filter(|m| m.scored) {
        for (own, side) in m.sides.into_iter().enumerate() {
            let standing = &mut standings[side];
            standing.board_points += m.points[own];
            match m.points[own].total_cmp(&m.points[1 - own]) {
                std::cmp::Ordering::Greater => standing.wins += 1,
                std::cmp::Ordering::Equal => standing.draws += 1,
                std::cmp::Ordering::Less => standing.losses += 1,
            }
        }
    }
    let match_points: Vec<u32> = standings.iter().map(Standing::match_points).collect();
    let mut opponents: Vec<Vec<(u32, f64)>> = vec![Vec::new(); standings.len()];
    for m in event.matches.iter().filter(|m| m.scored) {
        for (own, side) in m.sides.into_iter().enumerate() {
            opponents[side].push((match_points[m.sides[1 - own]], m.points[own]));
        }
    }
    for (standing, mut opponents) in standings.iter_mut().zip(opponents) {
        opponents.sort_by_key(|(match_points, _)| *match_points);
        let counted = opponents.iter().skip(1);
        standing.sonneborn_berger = counted
            .map(|(match_points, points)| f64::from(*match_points) * points)
            .sum();
    }
    standings
}
