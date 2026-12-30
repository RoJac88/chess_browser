//! Reading tournament games out of the three kinds of database.

use super::{TournamentFormat, TournamentGame, TournamentSide, is_unnamed};
use crate::types::{GameDate, GameResult, GameTags};
use crate::{ChessbaseDb, Database, PgnDatabase, Result};

/// A database that can produce the games around one tournament.
pub trait TournamentSource: crate::db_traits::sealed::Sealed {
    /// One game, or `None` when there is none with this id or it is deleted.
    fn tournament_game(&self, id: u32) -> Result<Option<TournamentGame>>;

    /// Every game that could belong to the seed's tournament: those with the
    /// same event name or, when the seed names none, those played at the
    /// same place around the same time without a name either.
    fn tournament_candidates(&self, seed: &TournamentGame) -> Result<Vec<TournamentGame>>;
}

/// How far from an unnamed seed's month its tournament is searched.
const UNNAMED_MONTHS: i32 = 1;

/// The months an unnamed seed's tournament is searched in, or `None` when
/// its place or its day is unknown and nothing can tie games to it.
pub(crate) fn unnamed_months(seed: &TournamentGame) -> Option<Vec<(u16, u8)>> {
    if !seed.site.chars().any(char::is_alphabetic) {
        return None;
    }
    let GameDate {
        year: Some(year),
        month: Some(month),
        day: Some(_),
    } = seed.date?
    else {
        return None;
    };
    let index = i32::from(year) * 12 + i32::from(month) - 1;
    Some(
        (index - UNNAMED_MONTHS..=index + UNNAMED_MONTHS)
            .map(|i| (i.div_euclid(12) as u16, (i.rem_euclid(12) + 1) as u8))
            .collect(),
    )
}

/// The candidate test for sources that keep their games in memory.
fn is_candidate(seed: &TournamentGame, months: Option<&[(u16, u8)]>, tags: &GameTags) -> bool {
    let event = tags.event.as_deref().unwrap_or("");
    if !is_unnamed(&seed.event) {
        return event == seed.event;
    }
    let month = tags.date.and_then(|date| Some((date.year?, date.month?)));
    is_unnamed(event)
        && tags.site.as_deref() == Some(seed.site.as_str())
        && matches!((months, month), (Some(months), Some(month)) if months.contains(&month))
}

fn from_tags(id: u32, tags: &GameTags, moves: u32) -> TournamentGame {
    let side = |name: &Option<String>, elo| TournamentSide {
        name: name.clone().unwrap_or_default(),
        elo,
        ..Default::default()
    };
    TournamentGame {
        id,
        white: side(&tags.white, tags.white_elo),
        black: side(&tags.black, tags.black_elo),
        event: tags.event.clone().unwrap_or_default(),
        site: tags.site.clone().unwrap_or_default(),
        date: tags.date,
        round: tags.round.clone(),
        board: None,
        result: tags.result.unwrap_or(GameResult::Unknown),
        moves,
        event_date: None,
        declared: None,
    }
}

/// Adds what the non-standard PGN tags say about the players and the event.
pub(crate) fn side_details<'a>(
    game: &mut TournamentGame,
    tags: impl IntoIterator<Item = (&'a str, &'a str)>,
) {
    let team = |value: &str| {
        let value = value.trim();
        value
            .chars()
            .any(char::is_alphanumeric)
            .then(|| value.to_string())
    };
    let fide_id = |value: &str| value.trim().parse().ok().filter(|&id: &u32| id != 0);
    for (name, value) in tags {
        match name {
            "WhiteFideId" => game.white.fide_id = fide_id(value),
            "BlackFideId" => game.black.fide_id = fide_id(value),
            "WhiteTeam" => game.white.team = team(value),
            "BlackTeam" => game.black.team = team(value),
            "EventDate" => {
                let complete = value
                    .parse::<GameDate>()
                    .is_ok_and(|d| super::day_number(Some(d)).is_some());
                game.event_date = complete.then(|| value.to_string());
            }
            "Board" => game.board = value.trim().parse().ok(),
            "EventType" => game.declared = declared_format(value),
            _ => {}
        }
    }
}

/// Reads an `EventType` tag. The vocabulary is ChessBase's (`tourn`,
/// `swiss`, `k.o.`, `schev`, `match`, each optionally with a `team-` prefix
/// and a time control), plus spellings seen in the wild.
pub(super) fn declared_format(value: &str) -> Option<TournamentFormat> {
    let value = value.trim().to_ascii_lowercase();
    let is = |prefixes: &[&str]| prefixes.iter().any(|prefix| value.starts_with(prefix));
    if is(&["team"]) {
        Some(TournamentFormat::Team)
    } else if is(&["k.o", "ko", "knock"]) {
        Some(TournamentFormat::Knockout)
    } else if is(&["swiss"]) {
        Some(TournamentFormat::Swiss)
    } else if is(&["tourn", "srr", "drr", "round"]) {
        Some(TournamentFormat::RoundRobin)
    } else if is(&["schev"]) {
        Some(TournamentFormat::Scheveningen)
    } else if is(&["match"]) {
        Some(TournamentFormat::Match)
    } else {
        None
    }
}

impl TournamentSource for Database {
    fn tournament_game(&self, id: u32) -> Result<Option<TournamentGame>> {
        self.tournament_metadata().tournament_game(id)
    }

    fn tournament_candidates(&self, seed: &TournamentGame) -> Result<Vec<TournamentGame>> {
        let metadata = self.tournament_metadata();
        if !is_unnamed(&seed.event) {
            return metadata.tournament_games_of_event(&seed.event);
        }
        match unnamed_months(seed) {
            Some(months) => metadata.tournament_games_at(&seed.site, &months),
            None => Ok(Vec::new()),
        }
    }
}

/// The tag pairs of a game's PGN text.
fn pgn_tags(text: &str) -> impl Iterator<Item = (&str, &str)> {
    text.lines()
        .map(str::trim)
        .skip_while(|line| line.is_empty())
        .take_while(|line| line.starts_with('['))
        .filter_map(|line| {
            let (name, rest) = line[1..].split_once(char::is_whitespace)?;
            let value = rest.trim_start().strip_prefix('"')?;
            Some((name, &value[..value.rfind('"')?]))
        })
}

impl PgnDatabase {
    fn tournament_row(&self, index: u32) -> Option<TournamentGame> {
        let (tags, moves) = self.tags_and_moves(index)?;
        let mut game = from_tags(index, tags, moves);
        side_details(
            &mut game,
            pgn_tags(self.raw_game_text(index).unwrap_or_default()),
        );
        Some(game)
    }
}

impl TournamentSource for PgnDatabase {
    fn tournament_game(&self, id: u32) -> Result<Option<TournamentGame>> {
        Ok(self.tournament_row(id))
    }

    fn tournament_candidates(&self, seed: &TournamentGame) -> Result<Vec<TournamentGame>> {
        let months = unnamed_months(seed);
        Ok((0..self.game_count())
            .filter(|&index| {
                self.tags_and_moves(index)
                    .is_some_and(|(tags, _)| is_candidate(seed, months.as_deref(), tags))
            })
            .filter_map(|index| self.tournament_row(index))
            .collect())
    }
}

impl TournamentSource for ChessbaseDb {
    fn tournament_game(&self, id: u32) -> Result<Option<TournamentGame>> {
        let Self::Classic(db) = self;
        Ok(db.tags_for(id as usize).map(|tags| {
            let idx = id as usize;
            let mut game = from_tags(id, &tags, db.stored_moves(idx));
            (game.event_date, game.declared) = db.tournament_details(idx);
            game.round = db.full_round(idx);
            [game.white.team, game.black.team] =
                db.teams_of(idx).map(|team| team.map(str::to_string));
            game
        }))
    }

    fn tournament_candidates(&self, seed: &TournamentGame) -> Result<Vec<TournamentGame>> {
        let Self::Classic(db) = self;
        let months = unnamed_months(seed);
        // Comparing the event through the tournament index first keeps this
        // to one pass over the headers, even with millions of games.
        let ids: Vec<u32> = if is_unnamed(&seed.event) {
            db.game_indices()
                .iter()
                .copied()
                .filter(|&id| {
                    db.tags_for(id as usize)
                        .is_some_and(|tags| is_candidate(seed, months.as_deref(), &tags))
                })
                .collect()
        } else {
            db.games_of_event(&seed.event)
        };
        let mut games = Vec::with_capacity(ids.len());
        for id in ids {
            games.extend(self.tournament_game(id)?);
        }
        Ok(games)
    }
}
