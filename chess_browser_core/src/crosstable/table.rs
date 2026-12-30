//! Scores, ratings and layout hints for a tournament's games.

use std::cmp::Ordering;
use std::collections::{BTreeSet, HashMap};

use super::bracket::{Bracket, bracket};
use super::detect::{Detected, Meeting, detect};
use super::teams::{self, TeamEvent};
use super::{
    Crosstable, CrosstableGame, CrosstablePlayer, CrosstableTeam, CrosstableView, Encounter,
    GridSection, Knockout, KnockoutTie, TeamMatch, TeamTable, TournamentFormat, TournamentGame,
    day_number, fold, is_unnamed, parse_round, players,
};
use crate::types::{GameDate, GameResult};

/// The most players or teams offered as a grid.
const MAX_GRID_PLAYERS: usize = 40;

/// What is collected about a player before the totals.
#[derive(Default)]
struct Entry<'a> {
    names: HashMap<&'a str, u32>,
    teams: HashMap<&'a str, u32>,
    elo: Option<u16>,
    wins: u32,
    draws: u32,
    losses: u32,
    rated_opponents: u32,
    rated_sum: u32,
    rated_score: f64,
}

/// A game with the numbers of its players, White first.
pub(super) type Seated<'a> = (&'a TournamentGame, [usize; 2]);

pub(super) fn build(seed: &TournamentGame, games: Vec<TournamentGame>) -> Crosstable {
    let (games, duplicates) = players::drop_copies(games, seed.id);
    let ids = players::identify(&games);
    // A game of a player against himself is an identity mix-up.
    let games: Vec<Seated> = games
        .iter()
        .zip(ids.sides)
        .filter(|(_, [white, black])| white != black)
        .collect();
    let declared = games
        .iter()
        .find_map(|(game, _)| game.declared)
        .or(seed.declared);

    let meetings = meetings(&games);
    let teams = teams::team_event(&games);
    let shape = match &teams {
        Some(event) => team_shape(event),
        None => detect(ids.count, &meetings, declared),
    };
    let format = match teams {
        Some(_) => TournamentFormat::Team,
        None => shape.format,
    };
    let bracket = match (&teams, shape.format) {
        (Some(event), TournamentFormat::Knockout) => {
            bracket(event.names.len(), &team_meetings(event))
        }
        (None, TournamentFormat::Knockout) => bracket(ids.count, &meetings),
        _ => None,
    };

    let mut table_players = table_players(ids.count, &games);
    if let Some(event) = &teams {
        // Under the names the matches use, which leave out some mistakes.
        for (name, lineup) in event.names.iter().zip(&event.lineups) {
            for &player in lineup {
                table_players[player].team = Some(name.clone());
            }
        }
    }
    let progress = |sides| progress(bracket.as_ref(), sides);
    let (table_players, position) = rank_players(
        table_players,
        format,
        // A team's bracket says nothing about its players.
        &if teams.is_none() {
            progress(ids.count)
        } else {
            vec![Progress::default(); ids.count]
        },
    );
    let team_ranks = teams
        .as_ref()
        .map(|event| rank_teams(event, shape.format, &progress(event.names.len()), seed));
    let team_table = teams
        .as_ref()
        .zip(team_ranks.as_deref())
        .map(|(event, ranks)| team_table(event, &shape, ranks, &position));
    let knockout = bracket.as_ref().map(|bracket| match (&teams, &team_ranks) {
        (Some(event), Some(ranks)) => knockout(bracket, ranks, |meeting| {
            event.matches[meeting].games.clone()
        }),
        _ => knockout(bracket, &position, |game| vec![game]),
    });

    let sections = match &team_table {
        // Two teams are two sides that met each other.
        Some(table) if table.teams.len() == 2 => facing(
            [0, 1].map(|team| table.teams[team].name.clone()),
            [0, 1].map(|team| table.teams[team].players.clone()),
        ),
        Some(_) => Vec::new(),
        None => sections(&shape, ids.count, &position),
    };
    let unnamed_event = is_unnamed(&seed.event);
    let rounds: BTreeSet<u32> = games
        .iter()
        .filter_map(|(game, _)| major_round(game))
        .collect();
    let views = match &team_table {
        Some(table) => team_views(table, knockout.is_some(), &sections),
        None if knockout.is_some() => vec![CrosstableView::Knockout, CrosstableView::Scores],
        None => views(ids.count, &games, rounds.len(), &sections),
    };
    let default_view = match format {
        // Place and date alone can sweep several events together.
        _ if unnamed_event && ids.count > 2 => CrosstableView::Scores,
        TournamentFormat::Team | TournamentFormat::Knockout => views[0],
        _ if ids.count == 2 => CrosstableView::Match,
        TournamentFormat::RoundRobin
        | TournamentFormat::Groups
        | TournamentFormat::Scheveningen => CrosstableView::Grid,
        TournamentFormat::Swiss => CrosstableView::Swiss,
        TournamentFormat::Match | TournamentFormat::Unknown => CrosstableView::Scores,
    };
    let dates = || {
        games
            .iter()
            .filter_map(|(game, _)| game.date)
            .filter(|date| date.year.is_some())
    };
    let by_date = |date: &GameDate| (date.year, date.month, date.day);

    Crosstable {
        event: if unnamed_event {
            String::new()
        } else {
            seed.event.clone()
        },
        site: common_site(&games),
        date_from: dates().min_by_key(by_date).map(GameDate::to_pgn_string),
        date_to: dates().max_by_key(by_date).map(GameDate::to_pgn_string),
        format,
        default_view: if views.contains(&default_view) {
            default_view
        } else {
            CrosstableView::Scores
        },
        views,
        players: table_players,
        games: games
            .iter()
            .map(|(game, [white, black])| CrosstableGame {
                id: game.id,
                white: position[*white],
                black: position[*black],
                result: game.result.as_pgn_str().to_string(),
                round: major_round(game),
            })
            .collect(),
        rounds: rounds.into_iter().collect(),
        sections,
        teams_missing: teams.is_none()
            && (declared == Some(TournamentFormat::Team) || suggests_teams(&seed.event)),
        team_table,
        knockout,
        seed_game: seed.id,
        duplicates,
        unnamed_event,
    }
}

/// Totals the players' games, in the order of their numbers.
fn table_players(count: usize, games: &[Seated]) -> Vec<CrosstablePlayer> {
    let entries = collect(count, games);
    let scores: Vec<f64> = entries
        .iter()
        .map(|entry| f64::from(entry.wins) + f64::from(entry.draws) / 2.0)
        .collect();
    let mut sonneborn_berger = vec![0.0; count];
    let mut buchholz = vec![0.0; count];
    for (game, [white, black]) in games {
        let Some(score) = white_score(game.result) else {
            continue;
        };
        buchholz[*white] += scores[*black];
        buchholz[*black] += scores[*white];
        sonneborn_berger[*white] += score * scores[*black];
        sonneborn_berger[*black] += (1.0 - score) * scores[*white];
    }
    entries
        .iter()
        .enumerate()
        .map(|(index, entry)| CrosstablePlayer {
            name: display_name(&entry.names),
            elo: entry.elo,
            team: most_common(&entry.teams),
            games: entry.wins + entry.draws + entry.losses,
            wins: entry.wins,
            draws: entry.draws,
            losses: entry.losses,
            score: scores[index],
            performance: performance(entry),
            sonneborn_berger: sonneborn_berger[index],
            buchholz: buchholz[index],
        })
        .collect()
}

/// Sorts the players for the table and returns where each of them went.
fn rank_players(
    players: Vec<CrosstablePlayer>,
    format: TournamentFormat,
    progress: &[Progress],
) -> (Vec<CrosstablePlayer>, Vec<u32>) {
    // Points first; each format has its customary way to break ties.
    let tie_break = |player: &CrosstablePlayer| match format {
        TournamentFormat::RoundRobin
        | TournamentFormat::Groups
        | TournamentFormat::Scheveningen => player.sonneborn_berger,
        TournamentFormat::Swiss => player.buchholz,
        _ => -f64::from(player.games),
    };
    let mut ranked: Vec<(usize, CrosstablePlayer)> = players.into_iter().enumerate().collect();
    ranked.sort_by(|(i, a), (j, b)| {
        progress[*j]
            .cmp(&progress[*i])
            .then(b.score.total_cmp(&a.score))
            .then(tie_break(b).total_cmp(&tie_break(a)))
            .then(b.performance.cmp(&a.performance))
            .then(b.elo.cmp(&a.elo))
            .then_with(|| a.name.cmp(&b.name))
    });
    let mut position = vec![0u32; ranked.len()];
    for (at, (index, _)) in ranked.iter().enumerate() {
        position[*index] = at as u32;
    }
    let players = ranked.into_iter().map(|(_, player)| player).collect();
    (players, position)
}

/// How far a side got in a knockout: the stage it last played in, whether
/// that was still for the title, and whether it won there.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
struct Progress(Option<(usize, bool, bool)>);

fn progress(bracket: Option<&Bracket>, sides: usize) -> Vec<Progress> {
    let mut progress = vec![Progress::default(); sides];
    // The ties come by stage, so each side's last one stays.
    for tie in bracket.iter().flat_map(|bracket| &bracket.ties) {
        for (at, side) in tie.sides.into_iter().enumerate() {
            progress[side] = Progress(Some((tie.stage, !tie.secondary, tie.decided && at == 0)));
        }
    }
    progress
}

fn knockout(
    bracket: &Bracket,
    position: &[u32],
    games_of: impl Fn(usize) -> Vec<usize>,
) -> Knockout {
    let ties = bracket.ties.iter().map(|tie| {
        let games = tie.meetings.iter().flat_map(|&meeting| games_of(meeting));
        KnockoutTie {
            encounter: Encounter {
                sides: tie.sides.map(|side| position[side]),
                points: tie.points,
                games: games.map(|game| game as u32).collect(),
            },
            stage: tie.stage as u32,
            decided: tie.decided,
            secondary: tie.secondary,
            third_place: tie.third_place,
            next: tie.next.map(|next| next as u32),
        }
    });
    Knockout {
        stages: bracket.stages.clone(),
        ties: ties.collect(),
    }
}

fn team_meetings(event: &TeamEvent) -> Vec<Meeting> {
    let meeting = |m: &teams::TeamMatch| Meeting {
        sides: m.sides,
        points: m.points,
        round: Some(m.round),
        order: m.order,
    };
    event.matches.iter().map(meeting).collect()
}

/// The format in which the teams met, found as for players.
fn team_shape(event: &TeamEvent) -> Detected {
    detect(event.names.len(), &team_meetings(event), None)
}

/// Where each team goes in the table: by match points and, in a Swiss, the
/// Sonneborn-Berger of Olympiads, otherwise board points. Olympiads before
/// 2008 went by board points first.
fn rank_teams(
    event: &TeamEvent,
    format: TournamentFormat,
    progress: &[Progress],
    seed: &TournamentGame,
) -> Vec<u32> {
    let year = seed.date.and_then(|date| date.year);
    let boards_first = is_olympiad(&seed.event) && year.is_some_and(|year| year < 2008);
    let keys: Vec<[f64; 3]> = teams::standings(event)
        .iter()
        .map(|standing| {
            let matches = f64::from(standing.match_points());
            let boards = standing.board_points;
            match format {
                _ if boards_first => [boards, matches, 0.0],
                TournamentFormat::Swiss => [matches, standing.sonneborn_berger, boards],
                _ => [matches, boards, 0.0],
            }
        })
        .collect();
    let mut order: Vec<usize> = (0..keys.len()).collect();
    order.sort_by(|&a, &b| {
        let mut by_points = keys[b].iter().zip(&keys[a]).map(|(b, a)| b.total_cmp(a));
        progress[b]
            .cmp(&progress[a])
            .then_with(|| by_points.find(|by| by.is_ne()).unwrap_or(Ordering::Equal))
            .then_with(|| event.names[a].cmp(&event.names[b]))
    });
    let mut position = vec![0; order.len()];
    for (at, &team) in order.iter().enumerate() {
        position[team] = at as u32;
    }
    position
}

fn team_table(event: &TeamEvent, shape: &Detected, ranks: &[u32], position: &[u32]) -> TeamTable {
    let standings = teams::standings(event);
    let mut teams: Vec<(u32, CrosstableTeam)> = standings
        .iter()
        .enumerate()
        .map(|(team, standing)| {
            let players = event.lineups[team].iter();
            (
                ranks[team],
                CrosstableTeam {
                    name: event.names[team].clone(),
                    wins: standing.wins,
                    draws: standing.draws,
                    losses: standing.losses,
                    match_points: standing.match_points(),
                    board_points: standing.board_points,
                    sonneborn_berger: standing.sonneborn_berger,
                    players: players.map(|&player| position[player]).collect(),
                },
            )
        })
        .collect();
    teams.sort_by_key(|(rank, _)| *rank);
    let rounds: BTreeSet<u32> = event.matches.iter().map(|m| m.round).collect();
    TeamTable {
        format: shape.format,
        sections: sections(shape, teams.len(), ranks),
        teams: teams.into_iter().map(|(_, team)| team).collect(),
        matches: event
            .matches
            .iter()
            .map(|m| TeamMatch {
                encounter: Encounter {
                    sides: m.sides.map(|side| ranks[side]),
                    points: m.points,
                    games: m.games.iter().map(|&game| game as u32).collect(),
                },
                round: m.round,
            })
            .collect(),
        rounds: rounds.into_iter().collect(),
    }
}

/// The views of a team event, the most fitting one first.
fn team_views(
    table: &TeamTable,
    knockout: bool,
    player_sections: &[GridSection],
) -> Vec<CrosstableView> {
    let mut views = Vec::new();
    if knockout {
        views.push(CrosstableView::Knockout);
    }
    if table.teams.len() == 2 {
        if player_sections
            .iter()
            .all(|section| section.columns.len() <= MAX_GRID_PLAYERS)
        {
            views.push(CrosstableView::Grid);
        }
        views.push(CrosstableView::TeamRounds);
    } else {
        let grid = !table.sections.is_empty();
        let round_robin = matches!(
            table.format,
            TournamentFormat::RoundRobin
                | TournamentFormat::Groups
                | TournamentFormat::Scheveningen
        );
        if grid && round_robin {
            views.push(CrosstableView::TeamGrid);
        }
        views.push(CrosstableView::TeamRounds);
        if grid && !round_robin && !knockout {
            views.push(CrosstableView::TeamGrid);
        }
    }
    views.push(CrosstableView::Scores);
    views
}

fn collect<'a>(count: usize, games: &[Seated<'a>]) -> Vec<Entry<'a>> {
    let mut entries: Vec<Entry> = (0..count).map(|_| Entry::default()).collect();
    for (game, [white, black]) in games {
        let score = white_score(game.result);
        for (player, side, opponent, score) in [
            (*white, &game.white, &game.black, score),
            (
                *black,
                &game.black,
                &game.white,
                score.map(|score| 1.0 - score),
            ),
        ] {
            let entry = &mut entries[player];
            *entry.names.entry(side.name.as_str()).or_default() += 1;
            if let Some(team) = &side.team {
                *entry.teams.entry(team).or_default() += 1;
            }
            // Games come in playing order, so this is the rating at the start.
            entry.elo = entry.elo.or(side.elo);
            let Some(score) = score else { continue };
            match score {
                1.0 => entry.wins += 1,
                0.0 => entry.losses += 1,
                _ => entry.draws += 1,
            }
            if let Some(elo) = opponent.elo {
                entry.rated_opponents += 1;
                entry.rated_sum += u32::from(elo);
                entry.rated_score += score;
            }
        }
    }
    entries
}

/// White's points, or `None` for a game without a result.
pub(super) fn white_score(result: GameResult) -> Option<f64> {
    match result {
        GameResult::WhiteWins => Some(1.0),
        GameResult::Draw => Some(0.5),
        GameResult::BlackWins => Some(0.0),
        GameResult::Unknown => None,
    }
}

fn performance(entry: &Entry) -> Option<i32> {
    if entry.rated_opponents == 0 {
        return None;
    }
    let opponents = f64::from(entry.rated_opponents);
    let average = (f64::from(entry.rated_sum) / opponents).round() as i32;
    Some(average + crate::database::fide_rating_difference(entry.rated_score / opponents))
}

/// The fullest spelling, and among equally long ones the most common.
fn display_name(names: &HashMap<&str, u32>) -> String {
    names
        .iter()
        .max_by_key(|&(name, count)| (name.chars().count(), *count, std::cmp::Reverse(*name)))
        .map(|(name, _)| name.to_string())
        .unwrap_or_default()
}

fn most_common(values: &HashMap<&str, u32>) -> Option<String> {
    values
        .iter()
        .max_by_key(|&(value, count)| (*count, std::cmp::Reverse(*value)))
        .map(|(value, _)| value.to_string())
}

/// The site most games name, passing over the links of online sources.
fn common_site(games: &[Seated]) -> String {
    let mut sites = HashMap::new();
    for (game, _) in games {
        if !game.site.contains("://") && game.site.chars().any(char::is_alphabetic) {
            *sites.entry(game.site.as_str()).or_default() += 1;
        }
    }
    most_common(&sites).unwrap_or_default()
}

fn major_round(game: &TournamentGame) -> Option<u32> {
    parse_round(game.round.as_deref()).major
}

fn meetings(games: &[Seated]) -> Vec<Meeting> {
    games
        .iter()
        .map(|(game, sides)| {
            let round = major_round(game);
            Meeting {
                sides: *sides,
                points: white_score(game.result).map_or([0.0; 2], |score| [score, 1.0 - score]),
                round,
                order: (day_number(game.date).unwrap_or(0), round.unwrap_or(0)),
            }
        })
        .collect()
}

/// Whether an event's name speaks of teams: "Bundesliga", "FRA-chT",
/// "TCh-HUN", "Thessaloniki ol", "World Teams".
pub(super) fn suggests_teams(event: &str) -> bool {
    fold(event)
        .split(|c: char| !c.is_alphanumeric())
        .any(|word| {
            is_olympiad(word)
                || word.starts_with("cht")
                    && word[3..].chars().all(|c| c.is_ascii_digit() || c == 'w')
                || word.ends_with("liga")
                || word.starts_with("mannschaft")
                || matches!(
                    word,
                    "tch" | "tt" | "team" | "teams" | "league" | "4ncl" | "equipos" | "equipes"
                )
        })
}

/// Whether an event's name is that of a chess Olympiad: "42nd Olympiad",
/// "Thessaloniki ol (Men)".
fn is_olympiad(event: &str) -> bool {
    fold(event)
        .split(|c: char| !c.is_alphanumeric())
        .any(|word| word.starts_with("olympiad") || word == "ol")
}

/// The grids of two sides whose players only met the other side's.
fn facing([a, b]: [String; 2], [rows, columns]: [Vec<u32>; 2]) -> Vec<GridSection> {
    let section = |title, rows, columns| GridSection {
        title: Some(title),
        rows,
        columns,
    };
    vec![
        section(a, rows.clone(), columns.clone()),
        section(b, columns, rows),
    ]
}

fn sections(shape: &Detected, players: usize, position: &[u32]) -> Vec<GridSection> {
    let place = |part: &[usize]| {
        let mut places: Vec<u32> = part.iter().map(|&player| position[player]).collect();
        places.sort_unstable();
        places
    };
    match shape.format {
        TournamentFormat::Scheveningen => {
            let sides = [place(&shape.parts[0]), place(&shape.parts[1])];
            facing(["Side 1".into(), "Side 2".into()], sides)
        }
        TournamentFormat::Groups => shape
            .parts
            .iter()
            .enumerate()
            .map(|(index, part)| {
                let part = place(part);
                GridSection {
                    title: Some(format!("Group {}", index + 1)),
                    rows: part.clone(),
                    columns: part,
                }
            })
            .collect(),
        _ if players > MAX_GRID_PLAYERS => Vec::new(),
        _ => {
            let all: Vec<u32> = (0..players as u32).collect();
            vec![GridSection {
                title: None,
                rows: all.clone(),
                columns: all,
            }]
        }
    }
}

fn views(
    players: usize,
    games: &[Seated],
    rounds: usize,
    sections: &[GridSection],
) -> Vec<CrosstableView> {
    let mut views = Vec::new();
    if players == 2 {
        views.push(CrosstableView::Match);
    }
    if players > 2 && !sections.is_empty() {
        views.push(CrosstableView::Grid);
    }
    let with_round = games
        .iter()
        .filter(|(game, _)| major_round(game).is_some())
        .count();
    if players > 2 && rounds >= 2 && with_round * 2 >= games.len() {
        views.push(CrosstableView::Swiss);
    }
    views.push(CrosstableView::Scores);
    views
}
