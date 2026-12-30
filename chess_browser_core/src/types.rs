use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportPhase {
    Opening,
    Parsing,
    Persisting,
    Completed,
}

impl ImportPhase {
    /// Canonical lowercase wire label (also used by progress DTOs).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Opening => "opening",
            Self::Parsing => "parsing",
            Self::Persisting => "persisting",
            Self::Completed => "completed",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ImportProgress {
    pub file: PathBuf,
    pub phase: ImportPhase,
    pub completed: u64,
    pub total: Option<u64>,
    pub games_added: u32,
    pub games_restored: u32,
    pub games_skipped: u32,
    pub errors: usize,
}

/// Marker for strict game identifiers. Each database kind owns its newtype so
/// a `CbdbGameId` cannot be fed to a `PgnDatabase` by accident; conversion to
/// the wire `u32` happens only at the DTO boundary (`dto.rs:GameRecordDto`).
pub trait GameId:
    Copy + Eq + std::hash::Hash + Ord + std::fmt::Debug + std::fmt::Display + From<u32> + Into<u32> + Send + Sync + 'static
{
}

/// Persistent identifier used by the CBDB storage and metadata layers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CbdbGameId(pub u32);

/// Ordinal identifier for a ChessBase Classic record (`*.cbh` index). Distinct
/// from `CbdbGameId` so CBH and CBDB ids cannot be mixed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CbhGameId(pub u32);

impl std::fmt::Display for CbdbGameId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl From<u32> for CbdbGameId {
    fn from(v: u32) -> Self {
        Self(v)
    }
}

impl From<CbdbGameId> for u32 {
    fn from(v: CbdbGameId) -> Self {
        v.0
    }
}

impl GameId for CbdbGameId {}

impl std::fmt::Display for CbhGameId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl From<u32> for CbhGameId {
    fn from(v: u32) -> Self {
        Self(v)
    }
}

impl From<CbhGameId> for u32 {
    fn from(v: CbhGameId) -> Self {
        v.0
    }
}

impl GameId for CbhGameId {}

#[derive(Debug, Clone)]
pub struct PositionMatch {
    pub game_id: CbdbGameId,
    pub ply: u32,
    pub game_hash: u64,
    pub initial_fen: String,
}

#[derive(Debug, Clone)]
pub struct ListedGame<Id: GameId = CbdbGameId> {
    pub id: Id,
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
    /// The game's opening, when it has a named one. Games in a CBDB from
    /// before schema v8 have none until they are classified; CBH games carry
    /// the ECO code from their header alone.
    pub opening: Option<crate::openings::OpeningKey>,
}

/// Convenience alias for the CBDB listing type.
pub type CbdbListedGame = ListedGame<CbdbGameId>;
/// Convenience alias for the CBH Classic listing type.
pub type CbhListedGame = ListedGame<CbhGameId>;

#[derive(Debug, Clone)]
pub struct GameInfo {
    pub id: CbdbGameId,
    pub initial_fen: String,
    pub moves: Vec<String>,
    pub tags: GameTags,
}

/// TypeScript-visible shape for JSON scalar slots (UCI option defaults,
/// engine `advanced` map values): string, number or boolean. This type is
/// never constructed, serialized, or deserialized — the Rust fields stay
/// `serde_json::Value` because the producers build them as such — it exists
/// only so specta can export the honest wire shape instead of inlining the
/// full `Value` union (whose `Number` variant specta-typescript refuses to
/// emit). `u32` is just the vehicle for emitting plain `number`; the wire
/// values are small by construction (UCI defaults, user-set scalars).
#[derive(
    Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, specta::Type,
)]
#[serde(untagged)]
pub enum JsonScalar {
    Text(String),
    Num(u32),
    Flag(bool),
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
pub struct PlayerEntry {
    pub name: String,
    pub games: u32,
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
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

/// Provider-neutral game-speed category, used by tracker filters. Adapters
/// map it to their own vocabulary (Lichess `perfType` / `speed`, chess.com
/// `time_class`).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum TimeControl {
    UltraBullet,
    Bullet,
    Blitz,
    Rapid,
    Classical,
    Correspondence,
}

impl TimeControl {
    /// Lichess-compatible identifier (`perfType`/`speed` value).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::UltraBullet => "ultraBullet",
            Self::Bullet => "bullet",
            Self::Blitz => "blitz",
            Self::Rapid => "rapid",
            Self::Classical => "classical",
            Self::Correspondence => "correspondence",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "ultraBullet" | "ultrabullet" | "ultra_bullet" => Some(Self::UltraBullet),
            "bullet" => Some(Self::Bullet),
            "blitz" => Some(Self::Blitz),
            "rapid" => Some(Self::Rapid),
            "classical" => Some(Self::Classical),
            "correspondence" | "daily" => Some(Self::Correspondence),
            _ => None,
        }
    }
}

impl std::fmt::Display for TimeControl {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Provider-neutral chess variant, used by tracker filters. Adapters map it
/// to their own vocabulary (Lichess `variant`, chess.com `rules`).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum Variant {
    Standard,
    Chess960,
    Crazyhouse,
    Antichess,
    Atomic,
    Horde,
    KingOfTheHill,
    RacingKings,
    ThreeCheck,
}

impl Variant {
    /// Lichess-compatible identifier.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::Chess960 => "chess960",
            Self::Crazyhouse => "crazyhouse",
            Self::Antichess => "antichess",
            Self::Atomic => "atomic",
            Self::Horde => "horde",
            Self::KingOfTheHill => "kingOfTheHill",
            Self::RacingKings => "racingKings",
            Self::ThreeCheck => "threeCheck",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "standard" => Some(Self::Standard),
            "chess960" => Some(Self::Chess960),
            "crazyhouse" => Some(Self::Crazyhouse),
            "antichess" => Some(Self::Antichess),
            "atomic" => Some(Self::Atomic),
            "horde" => Some(Self::Horde),
            "kingOfTheHill" | "king_of_the_hill" | "king-of-the-hill" => Some(Self::KingOfTheHill),
            "racingKings" | "racing_kings" | "racing-kings" => Some(Self::RacingKings),
            "threeCheck" | "three_check" | "three-check" => Some(Self::ThreeCheck),
            _ => None,
        }
    }
}

impl std::fmt::Display for Variant {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Provider-neutral metadata about a fetched game, used by the engine to
/// apply filters a provider cannot push down to its API. Adapters populate
/// what they can; missing fields simply cannot be post-filtered on.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GameMeta {
    pub time_control: Option<TimeControl>,
    pub variant: Option<Variant>,
    pub rated: Option<bool>,
    pub white: Option<String>,
    pub black: Option<String>,
    /// Game creation time in epoch milliseconds (compared against the
    /// `since`/`until` filters when they are not server-side).
    pub created_at_ms: Option<i64>,
}

/// One game fetched from an external provider (a tracker source), ready to
/// be imported into a CBDB. `external_id` is the provider-scoped stable id
/// (e.g. a Lichess game id), stored for incremental fetch/cursor support and
/// live-update identity; `pgn` is the full PGN for exactly one game and is
/// parsed with the same machinery as a normal import.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExternalGame {
    pub external_id: String,
    pub pgn: String,
    pub meta: GameMeta,
}

/// Which indexes to skip building during an import. When deferred the
/// corresponding `positions.dirty`/`mask.dirty` marker is left behind so a
/// manual `reindex` is required before the index is searchable. This never
/// affects correctness — only whether searches are immediately available.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum DeferIndexes {
    /// Build both indexes inline (default).
    #[default]
    None,
    /// Skip the exact position index.
    Positions,
    /// Skip the piece-square mask index.
    Mask,
    /// Skip both indexes.
    All,
}

impl DeferIndexes {
    pub fn defer_positions(self) -> bool {
        matches!(self, Self::Positions | Self::All)
    }

    pub fn defer_mask(self) -> bool {
        matches!(self, Self::Mask | Self::All)
    }
}

/// Tunables for PGN imports that never affect correctness.
#[derive(Debug, Clone, Copy, Default)]
pub struct IngestOptions {
    /// Which indexes to leave dirty instead of building inline. Advanced
    /// / testing knob for `chess_browser_cli --defer-indexes`; the GUI
    /// always uses `None`.
    pub defer: DeferIndexes,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, specta::Type)]
#[serde(rename_all = "lowercase")]
pub enum Color {
    White,
    Black,
}

impl Color {
    pub fn from_pgn_char(value: u8) -> Option<Self> {
        match value {
            b'w' => Some(Self::White),
            b'b' => Some(Self::Black),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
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
            "1-0" => Ok(GameResult::WhiteWins),
            "0-1" => Ok(GameResult::BlackWins),
            "1/2-1/2" => Ok(GameResult::Draw),
            _ => Ok(GameResult::Unknown),
        }
    }
}

impl GameResult {
    pub fn as_pgn_str(self) -> &'static str {
        match self {
            Self::WhiteWins => "1-0",
            Self::BlackWins => "0-1",
            Self::Draw => "1/2-1/2",
            Self::Unknown => "*",
        }
    }
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub struct GameDate {
    pub year: Option<u16>,
    pub month: Option<u8>,
    pub day: Option<u8>,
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
            year: parts.first().and_then(|s| parse_component(s)),
            month: parts.get(1).and_then(|s| parse_component(s)),
            day: parts.get(2).and_then(|s| parse_component(s)),
        })
    }
}

impl GameDate {
    pub fn to_pgn_string(self) -> String {
        let year = self
            .year
            .map(|v| format!("{v:04}"))
            .unwrap_or_else(|| "????".into());
        let month = self
            .month
            .map(|v| format!("{v:02}"))
            .unwrap_or_else(|| "??".into());
        let day = self
            .day
            .map(|v| format!("{v:02}"))
            .unwrap_or_else(|| "??".into());
        format!("{year}.{month}.{day}")
    }

    pub fn from_html_string(s: &str) -> Option<Self> {
        let parts: Vec<&str> = s.trim().splitn(3, '-').collect();
        let year = parts.first().and_then(|p| p.parse::<u16>().ok());
        let month = parts.get(1).and_then(|p| p.parse::<u8>().ok());
        let day = parts.get(2).and_then(|p| p.parse::<u8>().ok());
        if year.is_some() || month.is_some() || day.is_some() {
            Some(Self { year, month, day })
        } else {
            None
        }
    }
}

#[derive(Debug, Clone)]
pub struct RangeFilter<T> {
    pub min: Option<T>,
    pub max: Option<T>,
}

#[derive(Debug, Clone)]
pub struct PlayerFilter {
    pub name: String,
    pub color: Option<Color>,
}

#[derive(Debug, Clone, Default)]
pub struct MetadataQuery {
    pub player: Option<PlayerFilter>,
    pub white: Option<String>,
    pub black: Option<String>,
    pub ignore_colors: bool,
    pub white_elo: Option<RangeFilter<u16>>,
    pub black_elo: Option<RangeFilter<u16>>,
    pub rating_diff: Option<RangeFilter<i32>>,
    pub event: Option<String>,
    pub site: Option<String>,
    pub date: Option<RangeFilter<GameDate>>,
    pub result: Option<GameResult>,
    pub round: Option<String>,
    pub moves: Option<RangeFilter<u32>>,
    /// Inclusive range of ECO codes, numbered as
    /// [`crate::openings::parse_eco`] does.
    pub eco: Option<RangeFilter<u16>>,
    /// Text the opening's name must contain, ignoring case.
    pub opening: Option<String>,
}

/// Paging controls shared by the paged-listing entry points.
#[derive(Debug, Clone, Copy)]
pub struct ListParams<'a> {
    /// Column name as accepted by the metadata store (e.g. `"date"`, `"id"`).
    pub sort: &'a str,
    pub descending: bool,
    pub offset: u64,
    pub limit: u32,
    /// When `false`, skips the COUNT(*) scan and reports a total of 0.
    pub include_total: bool,
}

#[derive(Debug, Clone, Default)]
pub struct FilterSpec {
    pub player: Option<String>,
    pub white: Option<String>,
    pub black: Option<String>,
    pub ignore_colors: bool,
    pub white_elo: Option<RangeFilter<u16>>,
    pub black_elo: Option<RangeFilter<u16>>,
    pub rating_diff: Option<RangeFilter<i32>>,
    pub event: Option<String>,
    pub site: Option<String>,
    pub round: Option<String>,
    pub result: Option<GameResult>,
    pub date: Option<RangeFilter<GameDate>>,
    pub moves: Option<RangeFilter<u32>>,
    pub eco: Option<RangeFilter<u16>>,
    pub opening: Option<String>,
}

impl FilterSpec {
    pub fn into_metadata_query(self) -> MetadataQuery {
        let non_empty = |value: Option<String>| value.filter(|value| !value.is_empty());
        MetadataQuery {
            player: non_empty(self.player).map(|name| PlayerFilter { name, color: None }),
            white: non_empty(self.white),
            black: non_empty(self.black),
            ignore_colors: self.ignore_colors,
            white_elo: self.white_elo,
            black_elo: self.black_elo,
            rating_diff: self.rating_diff,
            event: non_empty(self.event),
            site: non_empty(self.site),
            round: non_empty(self.round),
            result: self.result,
            date: self.date,
            moves: self.moves,
            eco: self.eco,
            opening: non_empty(self.opening),
        }
    }
}

#[derive(Debug, Clone)]
pub enum BoardFilter {
    Exact(String),
    Mask(Vec<MaskConstraint>),
}

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct GameTags {
    #[serde(default)]
    pub white: Option<String>,
    #[serde(default)]
    pub black: Option<String>,
    #[serde(default)]
    pub white_elo: Option<u16>,
    #[serde(default)]
    pub black_elo: Option<u16>,
    #[serde(default)]
    pub event: Option<String>,
    #[serde(default)]
    pub site: Option<String>,
    #[serde(default)]
    pub date: Option<GameDate>,
    #[serde(default)]
    pub round: Option<String>,
    #[serde(default)]
    pub result: Option<GameResult>,
}

/// Splits a raw PGN tag list into the non-standard ("custom") subset that
/// is not represented anywhere else in the database. Order is preserved so
/// exports can round-trip tags exactly as the source file listed them.
///
/// `FEN` (stored as the game's initial position) and `SetUp` (regenerated
/// alongside it by the exporter) are dropped; keeping them would make
/// exports emit duplicates.
pub fn split_custom_tags(raw_tags: &[(String, String)]) -> Vec<(String, String)> {
    let standard: std::collections::HashSet<&str> =
        crate::pgn_writer::STANDARD_TAGS.iter().copied().collect();
    raw_tags
        .iter()
        .filter(|(name, _)| {
            name != "FEN" && name != "SetUp" && !standard.contains(name.as_str())
        })
        .cloned()
        .collect()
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

impl PieceType {
    pub fn from_name(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "king" => Some(Self::King),
            "queen" => Some(Self::Queen),
            "rook" => Some(Self::Rook),
            "bishop" => Some(Self::Bishop),
            "knight" => Some(Self::Knight),
            "pawn" | "" => Some(Self::Pawn),
            _ => None,
        }
    }

    pub fn from_pgn_char(value: u8) -> Option<Self> {
        match value {
            b'K' => Some(Self::King),
            b'Q' => Some(Self::Queen),
            b'R' => Some(Self::Rook),
            b'B' => Some(Self::Bishop),
            b'N' => Some(Self::Knight),
            b'P' => Some(Self::Pawn),
            _ => None,
        }
    }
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
        assert_eq!(
            "garbage".parse::<GameResult>().unwrap(),
            GameResult::Unknown
        );
    }

    #[test]
    fn test_tag_trimming() {
        assert_eq!(
            "1-0  ".parse::<GameResult>().unwrap(),
            GameResult::WhiteWins
        );
        assert_eq!(" 0-1".parse::<GameResult>().unwrap(), GameResult::BlackWins);

        let d: GameDate = "  2023.05.14  ".parse().unwrap();
        assert_eq!(d.year, Some(2023));
        assert_eq!(d.month, Some(5));
        assert_eq!(d.day, Some(14));
    }
}
