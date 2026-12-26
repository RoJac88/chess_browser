use serde::{Deserialize, Serialize};

use chess_browser_core::{
    config::{Config, ConfigDiagnostic, ConfigLoadStatus},
    parse_square, BookIndexState, BookIndexStatus, BookPositionStats, GameDate, GameResult,
    ListedGame, MaskConstraint, PgnListedGame,
};

/// The startup configuration payload: one config file read per window, with
/// diagnostics computed from the already-loaded config.
#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ConfigStartupResult {
    pub config: Config,
    pub status: ConfigLoadStatus,
    pub diagnostics: Vec<ConfigDiagnostic>,
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct FsEntry {
    pub name: String,
    pub path: String,
    #[serde(rename = "entry_type")]
    pub entry_type: FsEntryType,
    #[serde(rename = "size_bytes")]
    #[specta(type = Option<specta_typescript::Number>)]
    pub size_bytes: Option<u64>,
    #[serde(rename = "modifiedMs")]
    #[specta(type = Option<specta_typescript::Number>)]
    pub modified_ms: Option<u64>,
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum FavoriteStatus {
    Available,
    Missing,
    Invalid,
    AccessDenied,
}

#[derive(Serialize, specta::Type)]
pub struct FavoriteEntry {
    pub name: String,
    pub path: String,
    #[serde(rename = "entry_type")]
    pub entry_type: FsEntryType,
    pub status: FavoriteStatus,
    pub error: Option<String>,
}

/// A pinned folder row for the file explorer: always a directory, resolved
/// with the same availability reporting as favorites so missing or
/// inaccessible pins render as dimmed error rows instead of vanishing.
#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PinnedFolderEntry {
    pub name: String,
    pub path: String,
    #[serde(rename = "entry_type")]
    pub entry_type: FsEntryType,
    #[serde(rename = "size_bytes")]
    #[specta(type = Option<specta_typescript::Number>)]
    pub size_bytes: Option<u64>,
    #[serde(rename = "modifiedMs")]
    #[specta(type = Option<specta_typescript::Number>)]
    pub modified_ms: Option<u64>,
    pub status: FavoriteStatus,
    pub error: Option<String>,
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum FsEntryType {
    Directory,
    PgnFile,
    Database,
    Chessbase,
    Executable,
}

#[derive(Serialize, specta::Type)]
pub struct EntryOperationFailure {
    pub path: String,
    pub message: String,
}

#[derive(Serialize, specta::Type)]
pub struct EntryOperationReport {
    pub succeeded: Vec<String>,
    pub failed: Vec<EntryOperationFailure>,
}

#[derive(Serialize, specta::Type)]
pub struct EntryMoveReport {
    pub moved: Vec<FsEntry>,
    pub failed: Vec<EntryOperationFailure>,
}

#[derive(Serialize, specta::Type)]
pub struct GameRecordDto {
    pub id: u32,
    pub white: String,
    pub black: String,
    pub white_elo: Option<i32>,
    pub black_elo: Option<i32>,
    pub event: String,
    pub site: String,
    pub date: String,
    pub date_year: Option<i32>,
    pub date_month: Option<i32>,
    pub date_day: Option<i32>,
    pub round: String,
    pub result: String,
    pub moves: u32,
    pub deleted: bool,
    /// ECO code of the game's opening (`B90`); empty without one.
    pub eco: String,
    /// The opening's name; empty without one, and for ChessBase games,
    /// whose headers record the ECO code alone.
    pub opening: String,
}

#[derive(Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct GamesQueryDto {
    #[serde(default)]
    pub filter: FilterDto,
    #[serde(default = "default_page_limit")]
    pub limit: u32,
    #[serde(default)]
    #[specta(type = specta_typescript::Number)]
    pub offset: u64,
    #[serde(default = "default_sort_column")]
    pub sort_column: String,
    #[serde(default)]
    pub descending: bool,
    /// Only the first page of a query generation needs the total; skipping
    /// the COUNT(*) on subsequent pages keeps deep paging cheap.
    #[serde(default = "default_true")]
    pub include_total: bool,
}

fn default_page_limit() -> u32 {
    500
}
fn default_sort_column() -> String {
    "date".into()
}
fn default_true() -> bool {
    true
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct GamesPageDto {
    #[specta(type = specta_typescript::Number)]
    pub total: u64,
    #[specta(type = specta_typescript::Number)]
    pub offset: u64,
    pub games: Vec<GameRecordDto>,
}

// --- Book tab (opening explorer) ---

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct BookMoveStatsDto {
    pub uci: String,
    pub san: String,
    #[specta(type = specta_typescript::Number)]
    pub games: u64,
    #[specta(type = specta_typescript::Number)]
    pub white_wins: u64,
    #[specta(type = specta_typescript::Number)]
    pub draws: u64,
    #[specta(type = specta_typescript::Number)]
    pub black_wins: u64,
    #[specta(type = specta_typescript::Number)]
    pub unknown: u64,
    pub avg_rating: Option<u16>,
    pub performance: Option<i32>,
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct BookPositionStatsDto {
    #[specta(type = specta_typescript::Number)]
    pub total_games: u64,
    #[specta(type = specta_typescript::Number)]
    pub white_wins: u64,
    #[specta(type = specta_typescript::Number)]
    pub draws: u64,
    #[specta(type = specta_typescript::Number)]
    pub black_wins: u64,
    #[specta(type = specta_typescript::Number)]
    pub unknown: u64,
    pub avg_rating: Option<u16>,
    pub performance: Option<i32>,
    pub moves: Vec<BookMoveStatsDto>,
}

impl From<BookPositionStats> for BookPositionStatsDto {
    fn from(stats: BookPositionStats) -> Self {
        Self {
            total_games: stats.total_games,
            white_wins: stats.white_wins,
            draws: stats.draws,
            black_wins: stats.black_wins,
            unknown: stats.unknown,
            avg_rating: stats.avg_rating,
            performance: stats.performance,
            moves: stats
                .moves
                .into_iter()
                .map(|m| BookMoveStatsDto {
                    uci: m.uci,
                    san: m.san,
                    games: m.games,
                    white_wins: m.white_wins,
                    draws: m.draws,
                    black_wins: m.black_wins,
                    unknown: m.unknown,
                    avg_rating: m.avg_rating,
                    performance: m.performance,
                })
                .collect(),
        }
    }
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum BookIndexStateDto {
    Ready,
    Stale,
    Dirty,
    Missing,
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct BookIndexStatusDto {
    pub state: BookIndexStateDto,
    /// Edited games awaiting incremental re-indexing (stale state only).
    #[specta(type = specta_typescript::Number)]
    pub pending: u64,
    #[specta(type = specta_typescript::Number)]
    pub exact_segments: u64,
    #[specta(type = specta_typescript::Number)]
    pub game_count: u64,
    /// False until the v5 book start columns are backfilled: the tab must
    /// show the hard-block backfill loader instead of querying `START_FEN`.
    pub book_start_ready: bool,
}

impl From<BookIndexStatus> for BookIndexStatusDto {
    fn from(status: BookIndexStatus) -> Self {
        Self {
            state: match status.state {
                BookIndexState::Ready => BookIndexStateDto::Ready,
                BookIndexState::Stale { .. } => BookIndexStateDto::Stale,
                BookIndexState::Dirty => BookIndexStateDto::Dirty,
                BookIndexState::Missing => BookIndexStateDto::Missing,
            },
            pending: match status.state {
                BookIndexState::Stale { pending } => pending,
                _ => 0,
            },
            exact_segments: status.exact_segments as u64,
            game_count: status.game_count,
            book_start_ready: status.book_start_ready,
        }
    }
}

/// Selects a set of games either by explicit ids (user clicks, bounded) or as
/// "all games matching a filter" with optional exclusions, resolved entirely
/// on the backend so huge selections never cross the IPC boundary.
#[derive(Clone, Deserialize, specta::Type)]
#[serde(tag = "kind")]
pub enum GameSelectorDto {
    #[serde(rename = "ids")]
    Ids { ids: Vec<u32> },
    #[serde(rename = "allMatching")]
    AllMatching {
        #[serde(default)]
        filter: Option<Box<FilterDto>>,
        #[serde(default, rename = "excludeIds")]
        exclude_ids: Vec<u32>,
    },
}

impl GameSelectorDto {
    /// Converts the wire selector into the shared core type, which owns all
    /// resolution logic (`resolve_ids` / `stats` / `set_deleted`).
    pub fn to_core(&self) -> chess_browser_core::GameSelector {
        match self {
            GameSelectorDto::Ids { ids } => {
                chess_browser_core::GameSelector::Ids { ids: ids.clone() }
            }
            GameSelectorDto::AllMatching {
                filter,
                exclude_ids,
            } => chess_browser_core::GameSelector::AllMatching {
                filter: filter
                    .as_deref()
                    .map(|f| Box::new(chess_browser_core::SelectionFilter {
                        metadata: filter_to_metadata_query(f),
                        board: filter_to_board_filter(f),
                    })),
                exclude_ids: exclude_ids.clone(),
            },
        }
    }
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SelectionStatsDto {
    #[specta(type = specta_typescript::Number)]
    pub total: u64,
    #[specta(type = specta_typescript::Number)]
    pub deletable: u64,
    #[specta(type = specta_typescript::Number)]
    pub restorable: u64,
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct GameIdsPageDto {
    #[specta(type = specta_typescript::Number)]
    pub total: u64,
    #[specta(type = specta_typescript::Number)]
    pub offset: u64,
    pub ids: Vec<u32>,
}

pub fn game_result_str(r: &Option<GameResult>) -> &str {
    r.map(GameResult::as_pgn_str).unwrap_or("*")
}

pub fn format_date(d: &Option<GameDate>) -> String {
    match d {
        Some(gd) => gd.to_pgn_string(),
        None => "????.??.??".into(),
    }
}

/// Field view shared by [`to_dto`] and [`pgn_to_dto`]: both listing types
/// differ only in their id/moves/deleted representation, so the mapping
/// logic (defaults, casts, date decomposition) exists exactly once.
struct GameRow<'a> {
    id: u32,
    white: Option<&'a str>,
    black: Option<&'a str>,
    white_elo: Option<u16>,
    black_elo: Option<u16>,
    event: Option<&'a str>,
    site: Option<&'a str>,
    date: &'a Option<GameDate>,
    round: Option<&'a str>,
    result: &'a Option<GameResult>,
    moves: u32,
    deleted: bool,
    opening: Option<chess_browser_core::openings::OpeningKey>,
}

impl<'a, Id: chess_browser_core::GameId> From<&'a ListedGame<Id>> for GameRow<'a> {
    fn from(g: &'a ListedGame<Id>) -> Self {
        Self {
            id: g.id.into(),
            white: g.white.as_deref(),
            black: g.black.as_deref(),
            white_elo: g.white_elo,
            black_elo: g.black_elo,
            event: g.event.as_deref(),
            site: g.site.as_deref(),
            date: &g.date,
            round: g.round.as_deref(),
            result: &g.result,
            moves: g.moves as u32,
            deleted: g.deleted,
            opening: g.opening,
        }
    }
}

impl<'a> From<&'a PgnListedGame> for GameRow<'a> {
    fn from(g: &'a PgnListedGame) -> Self {
        Self {
            id: g.id.0,
            white: g.white.as_deref(),
            black: g.black.as_deref(),
            white_elo: g.white_elo,
            black_elo: g.black_elo,
            event: g.event.as_deref(),
            site: g.site.as_deref(),
            date: &g.date,
            round: g.round.as_deref(),
            result: &g.result,
            moves: g.moves,
            deleted: false,
            opening: g.opening,
        }
    }
}

fn record_from_row(row: GameRow<'_>) -> GameRecordDto {
    let date_str = format_date(row.date);
    let (date_year, date_month, date_day) = match row.date {
        Some(gd) => (
            gd.year.map(|v| v as i32),
            gd.month.map(|v| v as i32),
            gd.day.map(|v| v as i32),
        ),
        None => (None, None, None),
    };

    GameRecordDto {
        id: row.id,
        white: row.white.unwrap_or_default().to_string(),
        black: row.black.unwrap_or_default().to_string(),
        white_elo: row.white_elo.map(|v| v as i32),
        black_elo: row.black_elo.map(|v| v as i32),
        event: row.event.unwrap_or_default().to_string(),
        site: row.site.unwrap_or_default().to_string(),
        date: date_str,
        date_year,
        date_month,
        date_day,
        round: row.round.unwrap_or_default().to_string(),
        result: game_result_str(row.result).to_string(),
        moves: row.moves,
        deleted: row.deleted,
        eco: row.opening.map(|key| key.eco()).unwrap_or_default(),
        opening: row
            .opening
            .and_then(|key| key.opening())
            .map(|opening| opening.name.to_string())
            .unwrap_or_default(),
    }
}

pub fn to_dto<Id: chess_browser_core::GameId>(g: ListedGame<Id>) -> GameRecordDto {
    record_from_row(GameRow::from(&g))
}

pub fn pgn_to_dto(g: PgnListedGame) -> GameRecordDto {
    record_from_row(GameRow::from(&g))
}

pub fn parse_result(s: &str) -> GameResult {
    s.parse().unwrap_or(GameResult::Unknown)
}

pub fn parse_date(s: &str) -> Option<GameDate> {
    GameDate::from_html_string(s)
}

#[derive(Clone, Default, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct FilterDto {
    pub player: Option<String>,
    pub white: Option<String>,
    pub black: Option<String>,
    #[serde(default)]
    pub ignore_colors: bool,
    pub white_min_elo: Option<i32>,
    pub white_max_elo: Option<i32>,
    pub black_min_elo: Option<i32>,
    pub black_max_elo: Option<i32>,
    pub min_rating_diff: Option<i32>,
    pub max_rating_diff: Option<i32>,
    pub event: Option<String>,
    pub site: Option<String>,
    pub round: Option<String>,
    pub results: Option<Vec<String>>,
    pub date_from: Option<String>,
    pub date_to: Option<String>,
    pub min_moves: Option<i32>,
    pub max_moves: Option<i32>,
    /// First and last ECO code of a range (`B90`, `B99`); either may be
    /// left out. A code that does not parse imposes nothing.
    pub eco_from: Option<String>,
    pub eco_to: Option<String>,
    /// Text the opening's name must contain, ignoring case.
    pub opening: Option<String>,
    pub board_mode: Option<String>,
    pub board_fen: Option<String>,
    pub board_pieces: Option<Vec<BoardPieceDto>>,
}

#[derive(Clone, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct BoardPieceDto {
    pub piece: String,
    pub color: String,
    pub square: String,
}

pub fn filter_to_metadata_query(f: &FilterDto) -> chess_browser_core::MetadataQuery {
    use chess_browser_core::{FilterSpec, RangeFilter};
    let result = f
        .results
        .as_ref()
        .and_then(|results| (results.len() == 1).then(|| parse_result(&results[0])));
    let date = match (&f.date_from, &f.date_to) {
        (Some(from), to) => Some(RangeFilter {
            min: parse_date(from),
            max: to.as_deref().and_then(parse_date),
        }),
        (None, Some(to)) => Some(RangeFilter {
            min: None,
            max: parse_date(to),
        }),
        (None, None) => None,
    };
    FilterSpec {
        player: f.player.clone(),
        white: f.white.clone(),
        black: f.black.clone(),
        ignore_colors: f.ignore_colors,
        white_elo: numeric_range(f.white_min_elo, f.white_max_elo).map(|range| RangeFilter {
            min: range.min.and_then(clamp_u16),
            max: range.max.and_then(clamp_u16),
        }),
        black_elo: numeric_range(f.black_min_elo, f.black_max_elo).map(|range| RangeFilter {
            min: range.min.and_then(clamp_u16),
            max: range.max.and_then(clamp_u16),
        }),
        rating_diff: numeric_range(f.min_rating_diff, f.max_rating_diff),
        event: f.event.clone(),
        site: f.site.clone(),
        round: f.round.clone(),
        result,
        date,
        moves: numeric_range(f.min_moves, f.max_moves).map(|range| RangeFilter {
            min: range.min.and_then(clamp_u32),
            max: range.max.and_then(clamp_u32),
        }),
        eco: {
            let parse = |code: &Option<String>| {
                code.as_deref().and_then(chess_browser_core::openings::parse_eco)
            };
            numeric_range(parse(&f.eco_from), parse(&f.eco_to))
        },
        opening: f.opening.clone(),
    }
    .into_metadata_query()
}

/// Bounds arriving from the UI are signed; negatives are meaningless
/// constraints (a plain `as` cast would wrap them to huge values), so they
/// drop the bound instead. Values above the target maximum clamp to it.
fn clamp_u16(value: i32) -> Option<u16> {
    u16::try_from(value).ok().or((value > 0).then_some(u16::MAX))
}

fn clamp_u32(value: i32) -> Option<u32> {
    u32::try_from(value).ok().or((value > 0).then_some(u32::MAX))
}

fn numeric_range<T>(min: Option<T>, max: Option<T>) -> Option<chess_browser_core::RangeFilter<T>> {
    match (min, max) {
        (None, None) => None,
        (min, max) => Some(chess_browser_core::RangeFilter { min, max }),
    }
}

pub fn filter_to_board_filter(f: &FilterDto) -> Option<chess_browser_core::BoardFilter> {
    match f.board_mode.as_deref() {
        Some("exact") => f
            .board_fen
            .as_ref()
            .filter(|fen| !fen.is_empty())
            .map(|fen| chess_browser_core::BoardFilter::Exact(fen.clone())),
        Some("mask") => f.board_pieces.as_ref().map(|pieces| {
            chess_browser_core::BoardFilter::Mask(
                pieces
                    .iter()
                    .filter_map(|p| {
                        let color = match p.color.to_ascii_lowercase().as_str() {
                            "white" => chess_browser_core::Color::White,
                            "black" => chess_browser_core::Color::Black,
                            _ => return None,
                        };
                        let piece = chess_browser_core::PieceType::from_name(&p.piece)?;
                        let square = parse_square(&p.square)?;
                        Some(MaskConstraint {
                            piece,
                            color,
                            square,
                        })
                    })
                    .collect(),
            )
        }),
        _ => None,
    }
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CopyGamesPgnDto {
    #[specta(type = specta_typescript::Number)]
    pub bytes: usize,
    #[specta(type = specta_typescript::Number)]
    pub count: usize,
    pub destination: String,
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PasteSourceDto {
    #[specta(type = specta_typescript::Number)]
    pub count: usize,
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PasteResolveDto {
    pub status: String,
    pub report: Option<IngestReportDto>,
    pub sources: Option<PasteSourcesDto>,
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PasteSourcesDto {
    pub system: PasteSourceDto,
    pub app: PasteSourceDto,
}

#[derive(Serialize, Deserialize, Clone, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ImportProgressDto {
    pub phase: String,
    #[specta(type = specta_typescript::Number)]
    pub file_index: usize,
    #[specta(type = specta_typescript::Number)]
    pub total_files: usize,
    pub file: String,
    #[specta(type = specta_typescript::Number)]
    pub completed: u64,
    #[specta(type = Option<specta_typescript::Number>)]
    pub total: Option<u64>,
    #[specta(type = specta_typescript::Number)]
    pub completed_work: u64,
    #[specta(type = specta_typescript::Number)]
    pub total_work: u64,
    pub games_added: u32,
    pub games_restored: u32,
    pub games_skipped: u32,
    #[specta(type = specta_typescript::Number)]
    pub error_count: usize,
    #[specta(type = Vec<(u32, String)>)]
    pub errors: Vec<(usize, String)>,
    pub error: Option<String>,
}

#[derive(Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
#[derive(Clone)]
pub struct TransferSourceDto {
    pub source_kind: String,
    pub source_path: String,
    pub source_pane: Option<String>,
    #[serde(default)]
    pub source_ids: Vec<u32>,
    #[serde(default)]
    pub all_games: bool,
    /// Optional selector refinement for cbdb sources carrying an
    /// all-matching selection (filter snapshot + exclusions).
    #[serde(default)]
    pub selector: Option<GameSelectorDto>,
    pub source_name: String,
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct TransferInspectionDto {
    pub source_ids: Vec<u32>,
    pub count: u32,
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct IngestReportDto {
    pub file: String,
    pub games_added: u32,
    pub games_restored: u32,
    pub games_skipped: u32,
    #[specta(type = Vec<(u32, String)>)]
    pub errors: Vec<(usize, String)>,
    pub error: Option<String>,
}

/// Header tags sent by the frontend inside save/copy/paste requests. The
/// frontend passes the viewer's `GameTagsView` object through verbatim with
/// snake_case keys (`white_elo`, `custom_tags`), so this struct must not use
/// `rename_all = "camelCase"`.
#[derive(Deserialize, specta::Type)]
pub struct SaveGameTagsDto {
    pub white: Option<String>,
    pub black: Option<String>,
    pub white_elo: Option<u16>,
    pub black_elo: Option<u16>,
    pub event: Option<String>,
    pub site: Option<String>,
    pub date: Option<String>,
    pub round: Option<String>,
    pub result: Option<String>,
    #[serde(default)]
    pub custom_tags: Vec<(String, String)>,
}

impl SaveGameTagsDto {
    pub fn into_tags(self) -> chess_browser_core::GameTags {
        let opt = |s: Option<String>| s.map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
        chess_browser_core::GameTags {
            white: opt(self.white),
            black: opt(self.black),
            white_elo: self.white_elo,
            black_elo: self.black_elo,
            event: opt(self.event),
            site: opt(self.site),
            date: self.date.and_then(|d| d.trim().parse::<GameDate>().ok()),
            round: opt(self.round),
            result: self
                .result
                .and_then(|r| r.trim().parse::<GameResult>().ok()),
        }
    }
}

#[derive(Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SaveGameRequest {
    pub game_id: u32,
    /// Overrides the stored starting position ("set up position"); absent or
    /// empty keeps the stored one.
    #[serde(default)]
    pub initial_fen: Option<String>,
    pub initial_comment: Option<String>,
    #[serde(default)]
    pub initial_tags: Vec<chess_browser_core::CommentTag>,
    pub annotations: Vec<chess_browser_core::AnnotatedMove>,
    pub tags: SaveGameTagsDto,
}

/// The viewer ships its full draft state for PGN text rendering; no game id
/// is needed because every source (including PGN files) renders from the
/// in-memory headers, position and moves.
#[derive(Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CopyGameRequest {
    pub initial_fen: String,
    pub initial_comment: Option<String>,
    #[serde(default)]
    pub initial_tags: Vec<chess_browser_core::CommentTag>,
    pub annotations: Vec<chess_browser_core::AnnotatedMove>,
    pub tags: SaveGameTagsDto,
}

#[derive(Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PasteGameRequest {
    pub game_id: u32,
    pub initial_fen: String,
    pub initial_comment: Option<String>,
    #[serde(default)]
    pub initial_tags: Vec<chess_browser_core::CommentTag>,
    pub annotations: Vec<chess_browser_core::AnnotatedMove>,
    pub tags: SaveGameTagsDto,
    pub pgn: String,
    pub mode: Option<String>,
}

#[derive(Serialize, specta::Type)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum PasteOutcomeDto {
    Applied {
        data: Box<chess_browser_core::GameViewData>,
    },
    Conflict {
        #[specta(type = specta_typescript::Number)]
        ply: usize,
        buffer_san: String,
        pasted_san: String,
        can_insert_variation: bool,
    },
}

#[derive(Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CreateGameRequest {
    pub initial_fen: String,
    pub initial_comment: Option<String>,
    #[serde(default)]
    pub initial_tags: Vec<chess_browser_core::CommentTag>,
    pub annotations: Vec<chess_browser_core::AnnotatedMove>,
    pub tags: SaveGameTagsDto,
}

/// Bundles a request's initial comment, header tags and move annotations
/// into the core [`chess_browser_core::AnnotatedGame`] shape shared by the
/// save, copy and paste flows.
pub fn assemble_annotations(
    initial_comment: Option<String>,
    initial_tags: Vec<chess_browser_core::CommentTag>,
    annotations: Vec<chess_browser_core::AnnotatedMove>,
) -> chess_browser_core::AnnotatedGame {
    chess_browser_core::AnnotatedGame {
        initial_comment,
        initial_tags,
        moves: annotations,
    }
}

#[derive(Clone, Serialize, Deserialize, specta::Type)]
pub struct GamesChangedDto {
    pub path: String,
}

#[derive(Serialize, specta::Type)]
pub struct PgnErrorDto {
    #[specta(type = specta_typescript::Number)]
    pub section: usize,
    pub message: String,
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ClipboardSourceDto {
    pub status: String,
    pub games: Vec<GameRecordDto>,
    pub errors: Vec<PgnErrorDto>,
    pub error: Option<String>,
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ClipboardDbDto {
    pub system: ClipboardSourceDto,
    pub app: ClipboardSourceDto,
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ClipboardWriteBackDto {
    pub write_back_failed: bool,
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ClipboardMoveDto {
    pub moved: u32,
    pub write_back_failed: bool,
}

#[derive(Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ClipboardChangedDto {
    pub pane: String,
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct FilePropertiesDto {
    pub name: String,
    pub path: String,
    pub entry_type: String,
    #[specta(type = specta_typescript::Number)]
    pub size_bytes: u64,
    #[specta(type = Option<specta_typescript::Number>)]
    pub created_at: Option<u64>,
    #[specta(type = specta_typescript::Number)]
    pub game_count: u64,
    /// CBDB format version of `games.dat`; `None` for plain PGN files.
    pub format_version: Option<u16>,
    /// True when the format version matches the running build.
    pub format_current: bool,
    pub imported_files: Vec<ImportedFileDto>,
    pub indexes: Vec<IndexDto>,
    // ---- v4 maintenance surface (databases only; empty/zero for PGN) ----
    /// Per-component payload versions as `(name, version)`.
    #[serde(default)]
    pub components: Vec<ComponentVersionDto>,
    /// Soft-deleted games awaiting purge.
    #[serde(default)]
    #[specta(type = specta_typescript::Number)]
    pub deleted_games: u64,
    #[serde(default)]
    pub storage: Vec<StorageEntryDto>,
    #[serde(default)]
    pub games_file: Option<GamesFileStatsDto>,
    /// Games queued for incremental re-indexing.
    #[serde(default)]
    #[specta(type = specta_typescript::Number)]
    pub pending_edits: u64,
    /// Tombstoned postings awaiting physical pruning by compaction.
    #[serde(default)]
    #[specta(type = specta_typescript::Number)]
    pub tombstones: u64,
    /// Readable name of an operation found unfinished in the journal, if any.
    #[serde(default)]
    pub journal_pending_op: Option<String>,
    #[serde(default)]
    pub filters: Vec<FilterCoverageDto>,
    #[serde(default)]
    pub integrity_problems: Vec<IntegrityProblemDto>,
    /// Files that make up a ChessBase database (`name.cbh` plus every
    /// `name.*` companion with a three-letter extension); empty otherwise.
    #[serde(default)]
    pub associated_files: Vec<StorageEntryDto>,
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ComponentVersionDto {
    pub name: String,
    pub version: u16,
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct StorageEntryDto {
    pub name: String,
    #[specta(type = specta_typescript::Number)]
    pub size_bytes: u64,
}

/// What `games.dat` holds (see `chess_browser_core::GamesFileStats`).
#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct GamesFileStatsDto {
    #[specta(type = specta_typescript::Number)]
    pub records: u64,
    #[specta(type = specta_typescript::Number)]
    pub record_bytes: u64,
    /// Bytes left behind by edits, which vacuuming reclaims.
    #[specta(type = specta_typescript::Number)]
    pub reclaimable_bytes: u64,
    #[specta(type = specta_typescript::Number)]
    pub custom_start_records: u64,
}

impl From<chess_browser_core::GamesFileStats> for GamesFileStatsDto {
    fn from(stats: chess_browser_core::GamesFileStats) -> Self {
        Self {
            records: stats.records,
            record_bytes: stats.record_bytes,
            reclaimable_bytes: stats.reclaimable_bytes,
            custom_start_records: stats.custom_start_records,
        }
    }
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct FilterCoverageDto {
    pub index: String,
    #[specta(type = specta_typescript::Number)]
    pub segments_with_filter: u64,
    #[specta(type = specta_typescript::Number)]
    pub total_segments: u64,
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct IntegrityProblemDto {
    pub file: String,
    pub problem: String,
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct VerifyReportDto {
    pub files: Vec<VerifyFileDto>,
    #[specta(type = specta_typescript::Number)]
    pub records_checked: u64,
    #[specta(type = specta_typescript::Number)]
    pub idx_entries_checked: u64,
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct VerifyFileDto {
    pub path: String,
    pub ok: bool,
    pub problem: Option<String>,
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CompactionResultDto {
    pub indexes: Vec<IndexCompactionDto>,
    pub tombstones_cleared: bool,
    #[specta(type = specta_typescript::Number)]
    pub filters_backfilled: usize,
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct IndexCompactionDto {
    pub name: String,
    #[specta(type = specta_typescript::Number)]
    pub segments_before: usize,
    #[specta(type = specta_typescript::Number)]
    pub segments_after: usize,
    #[specta(type = specta_typescript::Number)]
    pub bytes_before: u64,
    #[specta(type = specta_typescript::Number)]
    pub bytes_after: u64,
    pub merged: bool,
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct MigrationResultDto {
    /// True when the database was upgraded; false when already current.
    pub migrated: bool,
    pub from_version: u16,
    /// Present when `migrated` is true.
    pub report: Option<MigrationReportDto>,
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct MigrationReportDto {
    #[specta(type = specta_typescript::Number)]
    pub files_scanned: usize,
    #[specta(type = specta_typescript::Number)]
    pub game_records_rewritten: u64,
    #[specta(type = specta_typescript::Number)]
    pub files_rewritten: usize,
    #[specta(type = specta_typescript::Number)]
    pub bytes_written: u64,
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ImportedFileDto {
    pub name: String,
    pub path: String,
    /// Content digest at import time (registry key), hex-encoded: xxh3-64 of
    /// the file bytes for PGN/CBH sources, the seeded digest of the game
    /// identity set for cbdb sources.
    pub file_hash: String,
    /// Ledger-derived presence of the games this file contributed;
    /// `None` when the file is untracked.
    pub presence: Option<SourcePresenceDto>,
}

/// Per-file game presence computed from the attribution ledger in
/// `metadata.db` — no source-file access involved.
#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SourcePresenceDto {
    /// Ledger count of games this file contributed; `null` when untracked.
    #[specta(type = Option<specta_typescript::Number>)]
    pub expected: Option<u64>,
    /// Contributed games that are still live (not soft-deleted).
    #[specta(type = specta_typescript::Number)]
    pub live: u64,
    /// Contributed games that are soft-deleted; reimport restores them.
    #[specta(type = specta_typescript::Number)]
    pub restorable: u64,
    /// Contributed games with no rows left (purged) or edited into a
    /// different identity; reimport adds the original back.
    #[specta(type = specta_typescript::Number)]
    pub missing: u64,
    /// True when the last import that registered this file was cancelled
    /// before completion; reimport finishes it.
    pub partial: bool,
}

/// The deferred O(database size) checks (games file stats, structural
/// integrity) that the instant properties snapshot leaves out.
#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct DeepChecksDto {
    pub games_file: Option<GamesFileStatsDto>,
    pub integrity_problems: Vec<IntegrityProblemDto>,
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct IndexDto {
    pub name: String,
    #[specta(type = specta_typescript::Number)]
    pub size_bytes: u64,
    /// Number of on-disk segments the index is spread across.
    pub segment_count: u32,
    /// True when a dirty marker says this index must be rebuilt before its
    /// next query.
    pub dirty: bool,
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct UciOptionDto {
    pub name: String,
    #[serde(rename = "type")]
    pub option_type: String,
    // Specta override: UCI defaults are always JSON scalars; the full
    // `Value` union is unexportable (its `Number` variant is BigInt-style).
    #[specta(type = Option<chess_browser_core::JsonScalar>)]
    pub default: Option<serde_json::Value>,
    #[specta(type = Option<specta_typescript::Number>)]
    pub min: Option<i64>,
    #[specta(type = Option<specta_typescript::Number>)]
    pub max: Option<i64>,
    pub vars: Option<Vec<String>>,
}

impl From<&vampirc_uci::UciOptionConfig> for UciOptionDto {
    fn from(option: &vampirc_uci::UciOptionConfig) -> Self {
        use vampirc_uci::UciOptionConfig;
        match option {
            UciOptionConfig::Check { name, default } => UciOptionDto {
                name: name.clone(),
                option_type: "check".into(),
                default: default.map(serde_json::Value::Bool),
                min: None,
                max: None,
                vars: None,
            },
            UciOptionConfig::Spin {
                name,
                default,
                min,
                max,
            } => UciOptionDto {
                name: name.clone(),
                option_type: "spin".into(),
                default: default.map(serde_json::Value::from),
                min: *min,
                max: *max,
                vars: None,
            },
            UciOptionConfig::Combo { name, default, var } => UciOptionDto {
                name: name.clone(),
                option_type: "combo".into(),
                default: default.clone().map(serde_json::Value::String),
                min: None,
                max: None,
                vars: Some(var.clone()),
            },
            UciOptionConfig::Button { name } => UciOptionDto {
                name: name.clone(),
                option_type: "button".into(),
                default: None,
                min: None,
                max: None,
                vars: None,
            },
            UciOptionConfig::String { name, default } => UciOptionDto {
                name: name.clone(),
                option_type: "string".into(),
                default: default.clone().map(serde_json::Value::String),
                min: None,
                max: None,
                vars: None,
            },
        }
    }
}

#[derive(Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct EngineHandshakeDto {
    pub name: String,
    pub author: Option<String>,
    pub options: Vec<UciOptionDto>,
}

#[derive(Serialize, Clone, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct EngineLineDto {
    pub pv: Vec<String>,
    pub uci_pv: Vec<String>,
    pub score_cp: Option<i32>,
    pub score_mate: Option<i32>,
}

#[derive(Serialize, Clone, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct EngineInfoDto {
    pub fen: String,
    pub depth: u32,
    pub max_depth_reached: bool,
    #[specta(type = specta_typescript::Number)]
    pub nps: u64,
    pub supports_multi_pv: bool,
    pub lines: Vec<EngineLineDto>,
    pub status: String,
}

// ---------------------------------------------------------------------------
// Background tasks
// ---------------------------------------------------------------------------

/// Snapshot of a task's progress. `total` is `None` when the operation
/// cannot know its total work upfront (indeterminate progress).
#[derive(Serialize, Deserialize, Clone, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct TaskProgressDto {
    #[specta(type = specta_typescript::Number)]
    pub current: u64,
    #[specta(type = Option<specta_typescript::Number>)]
    pub total: Option<u64>,
    pub message: String,
}

#[derive(Serialize, Deserialize, Clone, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct TaskTransferSourceDto {
    pub name: String,
    pub count: u32,
}

/// Structured content shown while a task awaits confirmation, so the Tasks
/// pane can render the same summary the old dialogs did.
#[derive(Serialize, Deserialize, Clone, specta::Type)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum TaskPayloadDto {
    ImportPgn {
        files: Vec<String>,
    },
    #[serde(rename_all = "camelCase")]
    GameTransfer {
        sources: Vec<TaskTransferSourceDto>,
        destination_name: String,
        destination_kind: String,
    },
    #[serde(rename_all = "camelCase")]
    TrackerRun {
        #[specta(type = specta_typescript::Number)]
        tracker_id: i64,
        tracker_name: String,
    },
    /// Engine analysis of one game window's buffer (`window_label`) or of
    /// stored games (`db_path` + `game_ids`). Windows showing a targeted
    /// game stay read-only while the task is active.
    #[serde(rename_all = "camelCase")]
    GameAnalysis {
        engine_name: String,
        depth: u32,
        window_label: Option<String>,
        db_path: Option<String>,
        game_ids: Vec<u32>,
    },
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum TaskStatusDto {
    AwaitingConfirmation,
    Queued,
    Running,
    Cancelling,
    Completed,
    Failed,
    Cancelled,
}

impl TaskStatusDto {
    pub fn is_terminal(self) -> bool {
        matches!(
            self,
            TaskStatusDto::Completed | TaskStatusDto::Failed | TaskStatusDto::Cancelled
        )
    }
}

/// One entry of the background task list. `result` carries the kind-specific
/// success payload (`IngestReportDto[]`, `CompactionResultDto`,
/// `VerifyReportDto`, ...), mirroring what the old modal dialogs displayed.
#[derive(Serialize, Deserialize, Clone, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct TaskDto {
    #[specta(type = specta_typescript::Number)]
    pub id: u64,
    /// Machine-readable kind: `import-pgn`, `import-transfer`, `verify`,
    /// `verify-deep`, `migrate`, `compact`, `vacuum`, `reindex`,
    /// `build-indexes`, `purge`.
    pub kind: String,
    pub title: String,
    pub target_path: Option<String>,
    pub target_name: String,
    pub status: TaskStatusDto,
    pub cancellable: bool,
    /// Unix epoch milliseconds.
    #[specta(type = specta_typescript::Number)]
    pub created_at: u64,
    #[specta(type = Option<specta_typescript::Number>)]
    pub started_at: Option<u64>,
    #[specta(type = Option<specta_typescript::Number>)]
    pub ended_at: Option<u64>,
    /// Deadline for the awaiting-confirmation auto-confirm countdown.
    #[specta(type = Option<specta_typescript::Number>)]
    pub auto_confirm_deadline: Option<u64>,
    pub payload: Option<TaskPayloadDto>,
    pub progress: Option<TaskProgressDto>,
    // Specta override: task results are arbitrary report JSON; `unknown`
    // matches the frontend contract (the full `Value` union is unexportable).
    #[specta(type = Option<specta_typescript::Unknown>)]
    pub result: Option<serde_json::Value>,
    pub error: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Regression guard: the properties dialog reads these camelCase
    /// fields directly.
    #[test]
    fn games_file_stats_serialize_camel_case() {
        let stats = GamesFileStatsDto::from(chess_browser_core::GamesFileStats {
            records: 3,
            record_bytes: 542,
            reclaimable_bytes: 166,
            custom_start_records: 1,
        });
        let json = serde_json::to_value(&stats).unwrap();
        assert_eq!(json["records"], 3);
        assert_eq!(json["recordBytes"], 542);
        assert_eq!(json["reclaimableBytes"], 166);
        assert_eq!(json["customStartRecords"], 1);
    }
}
