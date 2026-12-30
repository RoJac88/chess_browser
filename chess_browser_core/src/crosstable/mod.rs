//! Tournament crosstables, computed from the games alone.
//!
//! Given one game, [`crosstable`] finds the other games of its tournament,
//! works out which format was played, and scores the players. Nothing is
//! stored: the databases hold no tournament records (only ChessBase files
//! have some), so everything is inferred from the tags, in four steps:
//!
//! 1. [`grouping`] picks the seed's tournament out of all the games that
//!    share its event name, which often spans decades and several cities.
//! 2. [`players`] decides which names are the same person and drops copies
//!    of the same game.
//! 3. [`detect`] recognizes the format from who played whom.
//! 4. [`table`] totals scores, ratings and tie-breaks. Team events are put
//!    together into matches by [`teams`] first, and knockouts get their
//!    stages from [`bracket`].
//!
//! Scores can differ from the official ones: byes, forfeits and games
//! missing from the database are unknown here.

mod bracket;
mod detect;
mod grouping;
mod players;
mod sources;
mod table;
mod teams;
#[cfg(test)]
mod tests;

pub use sources::TournamentSource;
pub(crate) use sources::side_details;

use crate::types::{GameDate, GameResult};
use crate::{ChessBrowserError, Result};

/// One side of a [`TournamentGame`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TournamentSide {
    pub name: String,
    pub elo: Option<u16>,
    pub fide_id: Option<u32>,
    pub team: Option<String>,
}

/// What the crosstable needs to know about a game, whichever kind of
/// database it comes from.
#[derive(Debug, Clone)]
pub struct TournamentGame {
    pub id: u32,
    pub white: TournamentSide,
    pub black: TournamentSide,
    pub event: String,
    pub site: String,
    pub date: Option<GameDate>,
    pub round: Option<String>,
    /// The board in a team match (`Board`).
    pub board: Option<u32>,
    pub result: GameResult,
    pub moves: u32,
    /// The tournament's start date (`EventDate`), when complete.
    pub event_date: Option<String>,
    /// The format the source names (`EventType`), consulted only where the
    /// pairings leave the format open: these labels are often wrong.
    pub declared: Option<TournamentFormat>,
}

/// How a tournament was played.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum TournamentFormat {
    Match,
    RoundRobin,
    /// Several round robins under one event name.
    Groups,
    /// Two sides, everyone meeting everyone of the other side.
    Scheveningen,
    Swiss,
    Knockout,
    /// Any event between teams.
    Team,
    Unknown,
}

/// A way to lay the table out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum CrosstableView {
    /// Players against players.
    Grid,
    /// Players against rounds.
    Swiss,
    /// Two players, game by game.
    Match,
    /// The stages of a knockout, between players or teams.
    Knockout,
    /// Teams against teams.
    TeamGrid,
    /// Teams against rounds.
    TeamRounds,
    /// Totals only; fits every tournament.
    Scores,
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CrosstablePlayer {
    pub name: String,
    pub elo: Option<u16>,
    pub team: Option<String>,
    /// Games with a result; the totals below cover these.
    pub games: u32,
    pub wins: u32,
    pub draws: u32,
    pub losses: u32,
    #[specta(type = specta_typescript::Number)]
    pub score: f64,
    /// FIDE performance rating over the games against rated opponents.
    pub performance: Option<i32>,
    #[specta(type = specta_typescript::Number)]
    pub sonneborn_berger: f64,
    #[specta(type = specta_typescript::Number)]
    pub buchholz: f64,
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CrosstableGame {
    pub id: u32,
    /// Index into [`Crosstable::players`].
    pub white: u32,
    /// Index into [`Crosstable::players`].
    pub black: u32,
    pub result: String,
    pub round: Option<u32>,
}

/// Several games between two sides, scored together. The sides are players,
/// or teams in a team event.
#[derive(Debug, Clone, PartialEq, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Encounter {
    /// Indexes into [`Crosstable::players`] or [`TeamTable::teams`].
    pub sides: [u32; 2],
    #[specta(type = (specta_typescript::Number, specta_typescript::Number))]
    pub points: [f64; 2],
    /// Indexes into [`Crosstable::games`], by board or in playing order.
    pub games: Vec<u32>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct KnockoutTie {
    /// The winner comes first.
    pub encounter: Encounter,
    /// Index into [`Knockout::stages`].
    pub stage: u32,
    /// Whether a winner is known.
    pub decided: bool,
    /// Between two sides already beaten: a match for third or other places,
    /// or the losers' side of a double elimination.
    pub secondary: bool,
    pub third_place: bool,
    /// The tie the winner went on to, as an index into [`Knockout::ties`].
    pub next: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Knockout {
    /// Titles of the stages, first to last.
    pub stages: Vec<String>,
    /// By stage.
    pub ties: Vec<KnockoutTie>,
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CrosstableTeam {
    pub name: String,
    pub wins: u32,
    pub draws: u32,
    pub losses: u32,
    /// Two for a won match and one for a drawn one.
    pub match_points: u32,
    #[specta(type = specta_typescript::Number)]
    pub board_points: f64,
    /// The tie-break of Olympiads, which only suits a Swiss.
    #[specta(type = specta_typescript::Number)]
    pub sonneborn_berger: f64,
    /// Indexes into [`Crosstable::players`], about in board order.
    pub players: Vec<u32>,
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct TeamMatch {
    pub encounter: Encounter,
    /// Counted from the order of play when the games number no rounds.
    pub round: u32,
}

/// The matches of a team event.
#[derive(Debug, Clone, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct TeamTable {
    /// How the teams were paired.
    pub format: TournamentFormat,
    /// Best first.
    pub teams: Vec<CrosstableTeam>,
    /// In playing order.
    pub matches: Vec<TeamMatch>,
    pub rounds: Vec<u32>,
    /// Indexes into [`TeamTable::teams`]; empty when there are too many
    /// teams for a grid.
    pub sections: Vec<GridSection>,
}

/// One block of a grid view; indexes into [`Crosstable::players`] or, for
/// teams, into [`TeamTable::teams`].
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct GridSection {
    pub title: Option<String>,
    pub rows: Vec<u32>,
    pub columns: Vec<u32>,
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Crosstable {
    /// Empty when the games name no event.
    pub event: String,
    pub site: String,
    /// PGN-style dates (`2013.03.15`, `??` for unknown parts).
    pub date_from: Option<String>,
    pub date_to: Option<String>,
    pub format: TournamentFormat,
    pub default_view: CrosstableView,
    /// The views that make sense for these games, always with `Scores`.
    pub views: Vec<CrosstableView>,
    /// By score, best first; in a knockout by how far they got.
    pub players: Vec<CrosstablePlayer>,
    /// In playing order.
    pub games: Vec<CrosstableGame>,
    /// Round numbers in order; empty when the games carry none.
    pub rounds: Vec<u32>,
    /// Empty when the field is too large for a grid.
    pub sections: Vec<GridSection>,
    /// The teams and their matches, when the games name the teams.
    pub team_table: Option<TeamTable>,
    /// The bracket of a knockout, between the teams if there are any.
    pub knockout: Option<Knockout>,
    /// The game the table was opened from. A dropped copy counts as the game
    /// that was kept, which then carries the seed's id.
    pub seed_game: u32,
    /// Copies of the same game that were left out.
    pub duplicates: u32,
    /// The games name no event, so they were grouped by place and date.
    pub unnamed_event: bool,
    /// This looks like a team event, but the games don't name the teams.
    pub teams_missing: bool,
}

/// Builds the crosstable of the tournament that game `id` belongs to.
pub fn crosstable<S: TournamentSource + ?Sized>(source: &S, id: u32) -> Result<Crosstable> {
    let seed = source
        .tournament_game(id)?
        .ok_or_else(|| ChessBrowserError::Other(format!("Game {id} not found")))?;
    let candidates = source.tournament_candidates(&seed)?;
    let games = grouping::tournament_of(&seed, candidates);
    Ok(table::build(&seed, games))
}

/// Whether an event tag identifies no tournament: empty, `?`, `-`, or only
/// digits, as in archives that put their issue number there.
pub(crate) fn is_unnamed(event: &str) -> bool {
    !event.chars().any(char::is_alphabetic)
}

/// Lowercases and strips the accents of Latin letters, so that spellings
/// from different sources compare equal.
fn fold(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars().flat_map(char::to_lowercase) {
        let plain = match c {
            'à'..='å' | 'ā' | 'ă' | 'ą' => "a",
            'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => "c",
            'ď' | 'đ' | 'ð' => "d",
            'è'..='ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => "e",
            'ĝ' | 'ğ' | 'ġ' | 'ģ' => "g",
            'ì'..='ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' => "i",
            'ķ' => "k",
            'ĺ' | 'ļ' | 'ľ' | 'ł' => "l",
            'ñ' | 'ń' | 'ņ' | 'ň' => "n",
            'ò'..='ö' | 'ø' | 'ō' | 'ŏ' | 'ő' => "o",
            'ŕ' | 'ř' => "r",
            'ś' | 'ŝ' | 'ş' | 'š' | 'ș' => "s",
            'ţ' | 'ť' | 'ț' => "t",
            'ù'..='ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => "u",
            'ý' | 'ÿ' => "y",
            'ź' | 'ż' | 'ž' => "z",
            'æ' => "ae",
            'œ' => "oe",
            'ß' => "ss",
            // Combining marks, for text stored in decomposed form.
            '\u{300}'..='\u{36f}' => "",
            _ => {
                out.push(c);
                continue;
            }
        };
        out.push_str(plain);
    }
    out
}

/// [`fold`], with every run of other characters as one space.
fn fold_words(text: &str) -> String {
    fold(text)
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Days since 1970-01-01, for complete dates.
fn day_number(date: Option<GameDate>) -> Option<i64> {
    let date = date?;
    let (y, m, d) = (
        i64::from(date.year?),
        i64::from(date.month?),
        i64::from(date.day?),
    );
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    // Howard Hinnant's days_from_civil.
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe - 719_468)
}

/// A round tag's round and its second number, which is a board in Swiss and
/// team events and a game number in knockouts.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
struct Round {
    major: Option<u32>,
    minor: Option<u32>,
}

/// Reads `7`, `7.12`, `7.2.1`, `?.3` and the like.
fn parse_round(text: Option<&str>) -> Round {
    let Some(text) = text else {
        return Round::default();
    };
    let mut parts = text.trim().split(['.', '/', ',']);
    let mut number = || {
        parts
            .next()
            .and_then(|part| part.trim().parse::<u32>().ok())
    };
    Round {
        major: number().filter(|&n| n > 0),
        minor: number(),
    }
}
