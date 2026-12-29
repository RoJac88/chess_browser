//! Scores, ratings and layout hints for a tournament's games.

use std::collections::{BTreeSet, HashMap};

use super::detect::{Detected, Encounter, detect};
use super::{
    Crosstable, CrosstableGame, CrosstablePlayer, CrosstableView, GridSection, TournamentFormat,
    TournamentGame, day_number, fold, is_unnamed, parse_round, players,
};
use crate::types::{GameDate, GameResult};

/// The largest field offered as a grid.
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

pub(super) fn build(seed: &TournamentGame, games: Vec<TournamentGame>) -> Crosstable {
    let (games, duplicates) = players::drop_copies(games, seed.id);
    let ids = players::identify(&games);
    // A game of a player against himself is an identity mix-up.
    let games: Vec<(&TournamentGame, [usize; 2])> = games
        .iter()
        .zip(ids.sides)
        .filter(|(_, [white, black])| white != black)
        .collect();

    let entries = collect(ids.count, &games);
    let scores: Vec<f64> = entries
        .iter()
        .map(|entry| f64::from(entry.wins) + f64::from(entry.draws) / 2.0)
        .collect();
    let mut sonneborn_berger = vec![0.0; ids.count];
    let mut buchholz = vec![0.0; ids.count];
    for (game, [white, black]) in &games {
        let Some(score) = white_score(game.result) else {
            continue;
        };
        buchholz[*white] += scores[*black];
        buchholz[*black] += scores[*white];
        sonneborn_berger[*white] += score * scores[*black];
        sonneborn_berger[*black] += (1.0 - score) * scores[*white];
    }
    let mut table_players: Vec<(usize, CrosstablePlayer)> = entries
        .iter()
        .enumerate()
        .map(|(index, entry)| {
            (
                index,
                CrosstablePlayer {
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
                },
            )
        })
        .collect();

    let declared = games
        .iter()
        .find_map(|(game, _)| game.declared)
        .or(seed.declared);
    let teams = names_teams(&games);
    let shape = if teams {
        Detected {
            format: TournamentFormat::Team,
            parts: Vec::new(),
        }
    } else {
        detect(ids.count, &encounters(&games), declared)
    };

    // Points first; each format has its customary way to break ties.
    let tie_break = |player: &CrosstablePlayer| match shape.format {
        TournamentFormat::RoundRobin
        | TournamentFormat::Groups
        | TournamentFormat::Scheveningen => player.sonneborn_berger,
        TournamentFormat::Swiss => player.buchholz,
        _ => -f64::from(player.games),
    };
    table_players.sort_by(|(_, a), (_, b)| {
        b.score
            .total_cmp(&a.score)
            .then(tie_break(b).total_cmp(&tie_break(a)))
            .then(b.performance.cmp(&a.performance))
            .then(b.elo.cmp(&a.elo))
            .then_with(|| a.name.cmp(&b.name))
    });
    let mut position = vec![0u32; ids.count];
    for (at, (index, _)) in table_players.iter().enumerate() {
        position[*index] = at as u32;
    }

    let unnamed_event = is_unnamed(&seed.event);
    let sections = sections(&shape, ids.count, &position);
    let rounds: BTreeSet<u32> = games
        .iter()
        .filter_map(|(game, _)| major_round(game))
        .collect();
    let views = views(ids.count, &games, rounds.len(), &sections);
    let default_view = match shape.format {
        // Place and date alone can sweep several events together.
        _ if unnamed_event && ids.count > 2 => CrosstableView::Scores,
        _ if ids.count == 2 => CrosstableView::Match,
        TournamentFormat::RoundRobin
        | TournamentFormat::Groups
        | TournamentFormat::Scheveningen => CrosstableView::Grid,
        TournamentFormat::Swiss => CrosstableView::Swiss,
        TournamentFormat::Match
        | TournamentFormat::Knockout
        | TournamentFormat::Team
        | TournamentFormat::Unknown => CrosstableView::Scores,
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
        format: shape.format,
        default_view: if views.contains(&default_view) {
            default_view
        } else {
            CrosstableView::Scores
        },
        views,
        players: table_players
            .into_iter()
            .map(|(_, player)| player)
            .collect(),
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
        seed_game: seed.id,
        duplicates,
        unnamed_event,
        teams_missing: !teams
            && (declared == Some(TournamentFormat::Team) || suggests_teams(&seed.event)),
    }
}

fn collect<'a>(count: usize, games: &[(&'a TournamentGame, [usize; 2])]) -> Vec<Entry<'a>> {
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
fn white_score(result: GameResult) -> Option<f64> {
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
fn common_site(games: &[(&TournamentGame, [usize; 2])]) -> String {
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

fn encounters(games: &[(&TournamentGame, [usize; 2])]) -> Vec<Encounter> {
    games
        .iter()
        .map(|(game, [white, black])| {
            let round = major_round(game);
            Encounter {
                white: *white,
                black: *black,
                score: white_score(game.result).unwrap_or(0.5),
                round,
                order: (day_number(game.date).unwrap_or(0), round.unwrap_or(0)),
            }
        })
        .collect()
}

/// Whether the games are team matches: nearly all name two different teams,
/// and those teams meet on several boards at a time.
fn names_teams(games: &[(&TournamentGame, [usize; 2])]) -> bool {
    /// Round, day and the two teams.
    type TeamMatch<'a> = (Option<u32>, Option<i64>, [&'a str; 2]);
    let mut matches: HashMap<TeamMatch, u32> = HashMap::new();
    let (mut named, mut different) = (0usize, 0usize);
    for (game, _) in games {
        let (Some(white), Some(black)) = (&game.white.team, &game.black.team) else {
            continue;
        };
        named += 1;
        if white == black {
            continue;
        }
        different += 1;
        let round = major_round(game);
        // The day tells matches apart only where there is no round: one
        // match can be played over two days.
        let day = if round.is_none() {
            day_number(game.date)
        } else {
            None
        };
        let teams = if white < black {
            [white.as_str(), black]
        } else {
            [black.as_str(), white]
        };
        *matches.entry((round, day, teams)).or_default() += 1;
    }
    if named == 0 || named * 5 < games.len() * 4 || different * 20 < named * 19 {
        return false;
    }
    let mut boards: Vec<u32> = matches.into_values().collect();
    boards.sort_unstable();
    boards[boards.len() / 2] >= 2
}

/// Whether an event's name speaks of teams: "Bundesliga", "FRA-chT",
/// "TCh-HUN", "Thessaloniki ol", "World Teams".
pub(super) fn suggests_teams(event: &str) -> bool {
    fold(event)
        .split(|c: char| !c.is_alphanumeric())
        .any(|word| {
            word.starts_with("cht") && word[3..].chars().all(|c| c.is_ascii_digit() || c == 'w')
                || word.ends_with("liga")
                || word.starts_with("olympiad")
                || word.starts_with("mannschaft")
                || matches!(
                    word,
                    "tch"
                        | "tt"
                        | "ol"
                        | "team"
                        | "teams"
                        | "league"
                        | "4ncl"
                        | "equipos"
                        | "equipes"
                )
        })
}

fn sections(shape: &Detected, players: usize, position: &[u32]) -> Vec<GridSection> {
    let place = |part: &[usize]| {
        let mut places: Vec<u32> = part.iter().map(|&player| position[player]).collect();
        places.sort_unstable();
        places
    };
    match shape.format {
        TournamentFormat::Scheveningen => {
            let [a, b] = [place(&shape.parts[0]), place(&shape.parts[1])];
            [("Side 1", &a, &b), ("Side 2", &b, &a)]
                .map(|(title, rows, columns)| GridSection {
                    title: Some(title.into()),
                    rows: rows.clone(),
                    columns: columns.clone(),
                })
                .into()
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
    games: &[(&TournamentGame, [usize; 2])],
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
