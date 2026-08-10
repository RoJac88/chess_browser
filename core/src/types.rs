use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct GameId(pub u32);

#[derive(Debug, Clone)]
pub struct PositionMatch {
    pub game_id: GameId,
    pub ply: u32,
    pub game_hash: u64,
    pub initial_fen: String,
}

#[derive(Debug, Clone)]
pub struct ListedGame {
    pub id: GameId,
    pub white: Option<String>,
    pub black: Option<String>,
    pub white_elo: Option<u16>,
    pub black_elo: Option<u16>,
    pub event: Option<String>,
    pub site: Option<String>,
    pub date: Option<GameDate>,
    pub round: Option<String>,
    pub result: Option<GameResult>,
    pub moves: u16,
    /// True when the game has been soft-deleted in the custom database format.
    /// Soft-deleted games stay listed (callers render them struck through) but
    /// cannot be opened or edited; the PGN format never sets this.
    pub deleted: bool,
}

#[derive(Debug, Clone)]
pub struct GameInfo {
    pub id: GameId,
    pub initial_fen: String,
    pub moves: Vec<String>,
    pub tags: GameTags,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct PlayerEntry {
    pub name: String,
    pub games: u32,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EventEntry {
    pub name: String,
    pub games: u32,
    pub year_from: Option<u16>,
    pub year_to: Option<u16>,
}

#[derive(Debug, Clone)]
pub struct IngestReport {
    pub file: PathBuf,
    pub games_added: u32,
    /// Soft-deleted games in the database that a duplicate import brought
    /// back to life (flag flipped to live; no new record was written).
    pub games_restored: u32,
    pub games_skipped: u32,
    pub errors: Vec<(usize, String)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Color {
    White,
    Black,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameResult {
    WhiteWins,
    BlackWins,
    Draw,
    Unknown,
}

impl std::str::FromStr for GameResult {
    type Err = ();

    fn from_str(s: &str) -> std::result::Result<Self, Self::Err> {
        match s.trim() {
            "1-0"     => Ok(GameResult::WhiteWins),
            "0-1"     => Ok(GameResult::BlackWins),
            "1/2-1/2" => Ok(GameResult::Draw),
            _         => Ok(GameResult::Unknown),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct GameDate {
    pub year:  Option<u16>,
    pub month: Option<u8>,
    pub day:   Option<u8>,
}

impl std::str::FromStr for GameDate {
    type Err = ();

    fn from_str(s: &str) -> std::result::Result<Self, Self::Err> {
        let parts: Vec<&str> = s.trim().splitn(3, '.').collect();

        fn parse_component<T: std::str::FromStr>(s: &str) -> Option<T> {
            if s == "??" || s == "????" || s.is_empty() {
                None
            } else {
                s.parse().ok()
            }
        }

        Ok(GameDate {
            year:  parts.first().and_then(|s| parse_component(s)),
            month: parts.get(1).and_then(|s| parse_component(s)),
            day:   parts.get(2).and_then(|s| parse_component(s)),
        })
    }
}

#[derive(Debug, Clone)]
pub struct RangeFilter<T> {
    pub min: Option<T>,
    pub max: Option<T>,
}

#[derive(Debug, Clone)]
pub struct PlayerFilter {
    pub name:  String,
    pub color: Option<Color>,
}

#[derive(Debug, Clone, Default)]
pub struct MetadataQuery {
    pub player:        Option<PlayerFilter>,
    pub white:         Option<String>,
    pub black:         Option<String>,
    pub ignore_colors: bool,
    pub white_elo:     Option<RangeFilter<u16>>,
    pub black_elo:     Option<RangeFilter<u16>>,
    pub rating_diff:   Option<RangeFilter<i32>>,
    pub event:         Option<String>,
    pub site:          Option<String>,
    pub date:          Option<RangeFilter<GameDate>>,
    pub result:        Option<GameResult>,
    pub round:         Option<String>,
    pub moves:         Option<RangeFilter<u32>>,
}

#[derive(Debug, Clone)]
pub enum BoardFilter {
    Exact(String),
    Mask(Vec<MaskConstraint>),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GameTags {
    pub white:     Option<String>,
    pub black:     Option<String>,
    pub white_elo: Option<u16>,
    pub black_elo: Option<u16>,
    pub event:     Option<String>,
    pub site:      Option<String>,
    pub date:      Option<GameDate>,
    pub round:     Option<String>,
    pub result:    Option<GameResult>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PieceType {
    King = 0,
    Queen = 1,
    Rook = 2,
    Bishop = 3,
    Knight = 4,
    Pawn = 5,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Square(pub u8);

pub fn parse_square(s: &str) -> Option<Square> {
    let b = s.as_bytes();
    if b.len() != 2 {
        return None;
    }
    let file = b[0];
    let rank = b[1];
    let f = match file {
        b'a'..=b'h' => file - b'a',
        _ => return None,
    };
    let r = match rank {
        b'1'..=b'8' => rank - b'1',
        _ => return None,
    };
    Some(Square(r * 8 + f))
}

pub fn square_name(sq: Square) -> String {
    let file = (sq.0 % 8) + b'a';
    let rank = (sq.0 / 8) + b'1';
    format!("{}{}", file as char, rank as char)
}

pub const fn piece_square_key(piece: PieceType, color: Color, square: Square) -> u64 {
    let p = piece as u64;
    let c = match color {
        Color::White => 0u64,
        Color::Black => 1u64,
    };
    let s = square.0 as u64;
    (p << 7) | (c << 6) | s
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MaskConstraint {
    pub piece: PieceType,
    pub color: Color,
    pub square: Square,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_game_date_full() {
        let d: GameDate = "2023.05.14".parse().unwrap();
        assert_eq!(d.year, Some(2023));
        assert_eq!(d.month, Some(5));
        assert_eq!(d.day, Some(14));
    }

    #[test]
    fn test_game_date_partial_unknown() {
        let d: GameDate = "2023.??.??".parse().unwrap();
        assert_eq!(d.year, Some(2023));
        assert_eq!(d.month, None);
        assert_eq!(d.day, None);
    }

    #[test]
    fn test_game_date_all_unknown() {
        let d: GameDate = "????.??.??".parse().unwrap();
        assert_eq!(d.year, None);
        assert_eq!(d.month, None);
        assert_eq!(d.day, None);
    }

    #[test]
    fn test_game_date_year_month_only() {
        let d: GameDate = "2023.05".parse().unwrap();
        assert_eq!(d.year, Some(2023));
        assert_eq!(d.month, Some(5));
        assert_eq!(d.day, None);
    }

    #[test]
    fn test_game_result_white_wins() {
        assert_eq!("1-0".parse::<GameResult>().unwrap(), GameResult::WhiteWins);
    }

    #[test]
    fn test_game_result_black_wins() {
        assert_eq!("0-1".parse::<GameResult>().unwrap(), GameResult::BlackWins);
    }

    #[test]
    fn test_game_result_draw() {
        assert_eq!("1/2-1/2".parse::<GameResult>().unwrap(), GameResult::Draw);
    }

    #[test]
    fn test_game_result_unknown() {
        assert_eq!("*".parse::<GameResult>().unwrap(), GameResult::Unknown);
        assert_eq!("garbage".parse::<GameResult>().unwrap(), GameResult::Unknown);
    }

    #[test]
    fn test_game_result_never_err() {
        assert!("1-0".parse::<GameResult>().is_ok());
        assert!("0-1".parse::<GameResult>().is_ok());
        assert!("1/2-1/2".parse::<GameResult>().is_ok());
        assert!("*".parse::<GameResult>().is_ok());
        assert!("".parse::<GameResult>().is_ok());
        assert!("random_string".parse::<GameResult>().is_ok());
    }

    #[test]
    fn test_tag_trimming() {
        assert_eq!("1-0  ".parse::<GameResult>().unwrap(), GameResult::WhiteWins);
        assert_eq!(" 0-1".parse::<GameResult>().unwrap(), GameResult::BlackWins);

        let d: GameDate = "  2023.05.14  ".parse().unwrap();
        assert_eq!(d.year, Some(2023));
        assert_eq!(d.month, Some(5));
        assert_eq!(d.day, Some(14));
    }
}
