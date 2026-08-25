use serde::{Deserialize, Serialize};
use std::collections::HashMap;

fn default_themes() -> HashMap<String, HashMap<String, String>> {
    let mut themes = HashMap::new();
    themes.insert(
        "solarized_dark".into(),
        HashMap::from([
            ("color_accent".into(), "#268BD2".into()),
            (
                "color_accent_focus".into(),
                "rgba(38, 139, 210, 0.25)".into(),
            ),
            ("color_accent_hover".into(), "#3F9FE0".into()),
            (
                "color_accent_soft".into(),
                "rgba(38, 139, 210, 0.15)".into(),
            ),
            ("color_bg_error".into(), "#3A1A17".into()),
            ("color_bg_hover".into(), "#0A4552".into()),
            ("color_bg_info".into(), "#0A3A45".into()),
            ("color_bg_primary".into(), "#002B36".into()),
            ("color_bg_secondary".into(), "#073642".into()),
            ("color_bg_success".into(), "#1F3A10".into()),
            ("color_bg_surface".into(), "#073642".into()),
            ("color_bg_warning".into(), "#3A3010".into()),
            ("color_border".into(), "#073642".into()),
            ("color_database".into(), "#B58900".into()),
            ("color_directory".into(), "#268BD2".into()),
            ("color_error".into(), "#DC322F".into()),
            ("color_info".into(), "#2AA198".into()),
            ("color_nag_blunder".into(), "#DC322F".into()),
            ("color_nag_brilliant".into(), "#268BD2".into()),
            ("color_nag_good".into(), "#859900".into()),
            ("color_nag_inaccuracy".into(), "#B58900".into()),
            ("color_nag_interesting".into(), "#2AA198".into()),
            ("color_nag_mistake".into(), "#CB4B16".into()),
            ("color_nag_other".into(), "#586E75".into()),
            ("color_overlay".into(), "rgba(0, 0, 0, 0.5)".into()),
            ("color_pgn".into(), "#859900".into()),
            ("color_result_draw".into(), "#586E75".into()),
            ("color_result_win_b".into(), "#DC322F".into()),
            ("color_result_win_w".into(), "#268BD2".into()),
            ("color_selection_bg".into(), "#268BD2".into()),
            (
                "color_selection_bg_soft".into(),
                "rgba(38, 139, 210, 0.25)".into(),
            ),
            ("color_selection_fg".into(), "#000000".into()),
            ("color_separator".into(), "#0A4552".into()),
            ("color_success".into(), "#859900".into()),
            ("color_text_comment".into(), "#6E8A93".into()),
            ("color_text_error".into(), "#DC322F".into()),
            ("color_text_info".into(), "#2AA198".into()),
            ("color_text_muted".into(), "#586E75".into()),
            ("color_text_on_accent".into(), "#FDF6E3".into()),
            ("color_text_primary".into(), "#93A1A1".into()),
            ("color_text_secondary".into(), "#839496".into()),
            ("color_text_success".into(), "#859900".into()),
            ("color_text_warning".into(), "#B58900".into()),
            ("color_warning".into(), "#B58900".into()),
        ]),
    );
    themes.insert(
        "claude_light".into(),
        HashMap::from([
            ("color_accent".into(), "#CC785C".into()),
            (
                "color_accent_focus".into(),
                "rgba(204, 120, 92, 0.25)".into(),
            ),
            ("color_accent_hover".into(), "#B96A4F".into()),
            (
                "color_accent_soft".into(),
                "rgba(204, 120, 92, 0.15)".into(),
            ),
            ("color_bg_error".into(), "#F5D5D0".into()),
            ("color_bg_hover".into(), "#ECE9DF".into()),
            ("color_bg_info".into(), "#E8F1FA".into()),
            ("color_bg_primary".into(), "#FAF9F5".into()),
            ("color_bg_secondary".into(), "#F0EEE6".into()),
            ("color_bg_success".into(), "#E8F5E9".into()),
            ("color_bg_surface".into(), "#FFFFFF".into()),
            ("color_bg_warning".into(), "#FFF4D6".into()),
            ("color_border".into(), "#E0DDD3".into()),
            ("color_database".into(), "#D4A017".into()),
            ("color_directory".into(), "#2E7CB8".into()),
            ("color_error".into(), "#C0392B".into()),
            ("color_info".into(), "#2E7CB8".into()),
            ("color_nag_blunder".into(), "#C0392B".into()),
            ("color_nag_brilliant".into(), "#2E7CB8".into()),
            ("color_nag_good".into(), "#4CAF50".into()),
            ("color_nag_inaccuracy".into(), "#D4A017".into()),
            ("color_nag_interesting".into(), "#6FA86F".into()),
            ("color_nag_mistake".into(), "#CC785C".into()),
            ("color_nag_other".into(), "#8E8E89".into()),
            ("color_overlay".into(), "rgba(0, 0, 0, 0.35)".into()),
            ("color_pgn".into(), "#6FA86F".into()),
            ("color_result_draw".into(), "#8E8E89".into()),
            ("color_result_win_b".into(), "#C0392B".into()),
            ("color_result_win_w".into(), "#2E7CB8".into()),
            ("color_selection_bg".into(), "#E4D3C7".into()),
            (
                "color_selection_bg_soft".into(),
                "rgba(204, 120, 92, 0.15)".into(),
            ),
            ("color_selection_fg".into(), "#000000".into()),
            ("color_separator".into(), "#D8D5CA".into()),
            ("color_success".into(), "#4CAF50".into()),
            ("color_text_comment".into(), "#8A3F68".into()),
            ("color_text_error".into(), "#C0392B".into()),
            ("color_text_info".into(), "#2E7CB8".into()),
            ("color_text_muted".into(), "#8E8E89".into()),
            ("color_text_on_accent".into(), "#FFFFFF".into()),
            ("color_text_primary".into(), "#3D3D3A".into()),
            ("color_text_secondary".into(), "#6B6B67".into()),
            ("color_text_success".into(), "#3E8E41".into()),
            ("color_text_warning".into(), "#A6790A".into()),
            ("color_warning".into(), "#E0A800".into()),
        ]),
    );
    themes.insert(
        "claude_dark".into(),
        HashMap::from([
            ("color_accent".into(), "#DA7756".into()),
            (
                "color_accent_focus".into(),
                "rgba(218, 119, 86, 0.25)".into(),
            ),
            ("color_accent_hover".into(), "#E8896A".into()),
            (
                "color_accent_soft".into(),
                "rgba(218, 119, 86, 0.15)".into(),
            ),
            ("color_bg_error".into(), "#5C231A".into()),
            ("color_bg_hover".into(), "#3A3A37".into()),
            ("color_bg_info".into(), "#0D2A3D".into()),
            ("color_bg_primary".into(), "#262624".into()),
            ("color_bg_secondary".into(), "#1F1E1D".into()),
            ("color_bg_success".into(), "#0D3312".into()),
            ("color_bg_surface".into(), "#30302E".into()),
            ("color_bg_warning".into(), "#4A3A00".into()),
            ("color_border".into(), "#3A3937".into()),
            ("color_database".into(), "#FFD700".into()),
            ("color_directory".into(), "#64B5F6".into()),
            ("color_error".into(), "#FF8A75".into()),
            ("color_info".into(), "#64B5F6".into()),
            ("color_nag_blunder".into(), "#FF6B5C".into()),
            ("color_nag_brilliant".into(), "#4A9EFF".into()),
            ("color_nag_good".into(), "#8BC34A".into()),
            ("color_nag_inaccuracy".into(), "#FFCF40".into()),
            ("color_nag_interesting".into(), "#A8D8A8".into()),
            ("color_nag_mistake".into(), "#DA7756".into()),
            ("color_nag_other".into(), "#8A887F".into()),
            ("color_overlay".into(), "rgba(0, 0, 0, 0.5)".into()),
            ("color_pgn".into(), "#A8D8A8".into()),
            ("color_result_draw".into(), "#ABA99F".into()),
            ("color_result_win_b".into(), "#FF6B5C".into()),
            ("color_result_win_w".into(), "#4A9EFF".into()),
            ("color_selection_bg".into(), "#4A3B32".into()),
            (
                "color_selection_bg_soft".into(),
                "rgba(218, 119, 86, 0.25)".into(),
            ),
            ("color_selection_fg".into(), "#FFFFFF".into()),
            ("color_separator".into(), "#45443F".into()),
            ("color_success".into(), "#4CAF50".into()),
            ("color_text_comment".into(), "#E4B8DE".into()),
            ("color_text_error".into(), "#FF8A75".into()),
            ("color_text_info".into(), "#64B5F6".into()),
            ("color_text_muted".into(), "#8A887F".into()),
            ("color_text_on_accent".into(), "#FFFFFF".into()),
            ("color_text_primary".into(), "#E8E6DC".into()),
            ("color_text_secondary".into(), "#ABA99F".into()),
            ("color_text_success".into(), "#8BC34A".into()),
            ("color_text_warning".into(), "#FFCF40".into()),
            ("color_warning".into(), "#E0A800".into()),
        ]),
    );
    themes.insert(
        "nord".into(),
        HashMap::from([
            ("color_accent".into(), "#88C0D0".into()),
            (
                "color_accent_focus".into(),
                "rgba(136, 192, 208, 0.25)".into(),
            ),
            ("color_accent_hover".into(), "#8FBCBB".into()),
            (
                "color_accent_soft".into(),
                "rgba(136, 192, 208, 0.15)".into(),
            ),
            ("color_bg_error".into(), "#4C2626".into()),
            ("color_bg_hover".into(), "#434C5E".into()),
            ("color_bg_info".into(), "#2E3A4A".into()),
            ("color_bg_primary".into(), "#2E3440".into()),
            ("color_bg_secondary".into(), "#3B4252".into()),
            ("color_bg_success".into(), "#2B3A2B".into()),
            ("color_bg_surface".into(), "#3B4252".into()),
            ("color_bg_warning".into(), "#4A3D1A".into()),
            ("color_border".into(), "#434C5E".into()),
            ("color_database".into(), "#EBCB8B".into()),
            ("color_directory".into(), "#81A1C1".into()),
            ("color_error".into(), "#BF616A".into()),
            ("color_info".into(), "#81A1C1".into()),
            ("color_nag_blunder".into(), "#BF616A".into()),
            ("color_nag_brilliant".into(), "#81A1C1".into()),
            ("color_nag_good".into(), "#A3BE8C".into()),
            ("color_nag_inaccuracy".into(), "#EBCB8B".into()),
            ("color_nag_interesting".into(), "#8FBCBB".into()),
            ("color_nag_mistake".into(), "#D08770".into()),
            ("color_nag_other".into(), "#8891A3".into()),
            ("color_overlay".into(), "rgba(0, 0, 0, 0.5)".into()),
            ("color_pgn".into(), "#A3BE8C".into()),
            ("color_result_draw".into(), "#8891A3".into()),
            ("color_result_win_b".into(), "#BF616A".into()),
            ("color_result_win_w".into(), "#81A1C1".into()),
            ("color_selection_bg".into(), "#5E81AC".into()),
            (
                "color_selection_bg_soft".into(),
                "rgba(94, 129, 172, 0.25)".into(),
            ),
            ("color_selection_fg".into(), "#000000".into()),
            ("color_separator".into(), "#4C566A".into()),
            ("color_success".into(), "#A3BE8C".into()),
            ("color_text_comment".into(), "#C9A6C4".into()),
            ("color_text_error".into(), "#BF616A".into()),
            ("color_text_info".into(), "#81A1C1".into()),
            ("color_text_muted".into(), "#9AA6B5".into()),
            ("color_text_on_accent".into(), "#2E3440".into()),
            ("color_text_primary".into(), "#ECEFF4".into()),
            ("color_text_secondary".into(), "#D8DEE9".into()),
            ("color_text_success".into(), "#A3BE8C".into()),
            ("color_text_warning".into(), "#EBCB8B".into()),
            ("color_warning".into(), "#EBCB8B".into()),
        ]),
    );
    themes.insert(
        "solarized_light".into(),
        HashMap::from([
            ("color_accent".into(), "#268BD2".into()),
            (
                "color_accent_focus".into(),
                "rgba(38, 139, 210, 0.25)".into(),
            ),
            ("color_accent_hover".into(), "#2273B0".into()),
            (
                "color_accent_soft".into(),
                "rgba(38, 139, 210, 0.15)".into(),
            ),
            ("color_bg_error".into(), "#F5DFDA".into()),
            ("color_bg_hover".into(), "#E4DDC7".into()),
            ("color_bg_info".into(), "#DDEEF5".into()),
            ("color_bg_primary".into(), "#FDF6E3".into()),
            ("color_bg_secondary".into(), "#EEE8D5".into()),
            ("color_bg_success".into(), "#EAF0D0".into()),
            ("color_bg_surface".into(), "#FDF6E3".into()),
            ("color_bg_warning".into(), "#F5ECD0".into()),
            ("color_border".into(), "#EEE8D5".into()),
            ("color_database".into(), "#B58900".into()),
            ("color_directory".into(), "#268BD2".into()),
            ("color_error".into(), "#DC322F".into()),
            ("color_info".into(), "#2AA198".into()),
            ("color_nag_blunder".into(), "#DC322F".into()),
            ("color_nag_brilliant".into(), "#268BD2".into()),
            ("color_nag_good".into(), "#859900".into()),
            ("color_nag_inaccuracy".into(), "#B58900".into()),
            ("color_nag_interesting".into(), "#2AA198".into()),
            ("color_nag_mistake".into(), "#CB4B16".into()),
            ("color_nag_other".into(), "#93A1A1".into()),
            ("color_overlay".into(), "rgba(0, 0, 0, 0.35)".into()),
            ("color_pgn".into(), "#859900".into()),
            ("color_result_draw".into(), "#93A1A1".into()),
            ("color_result_win_b".into(), "#DC322F".into()),
            ("color_result_win_w".into(), "#268BD2".into()),
            ("color_selection_bg".into(), "#268BD2".into()),
            (
                "color_selection_bg_soft".into(),
                "rgba(38, 139, 210, 0.15)".into(),
            ),
            ("color_selection_fg".into(), "#000000".into()),
            ("color_separator".into(), "#E4DDC7".into()),
            ("color_success".into(), "#859900".into()),
            ("color_text_comment".into(), "#47585C".into()),
            ("color_text_error".into(), "#DC322F".into()),
            ("color_text_info".into(), "#2AA198".into()),
            ("color_text_muted".into(), "#93A1A1".into()),
            ("color_text_on_accent".into(), "#FDF6E3".into()),
            ("color_text_primary".into(), "#657B83".into()),
            ("color_text_secondary".into(), "#839496".into()),
            ("color_text_success".into(), "#859900".into()),
            ("color_text_warning".into(), "#B58900".into()),
            ("color_warning".into(), "#B58900".into()),
        ]),
    );
    themes.insert(
        "gruvbox".into(),
        HashMap::from([
            ("color_accent".into(), "#FE8019".into()),
            (
                "color_accent_focus".into(),
                "rgba(254, 128, 25, 0.25)".into(),
            ),
            ("color_accent_hover".into(), "#D65D0E".into()),
            (
                "color_accent_soft".into(),
                "rgba(254, 128, 25, 0.15)".into(),
            ),
            ("color_bg_error".into(), "#4A1E1E".into()),
            ("color_bg_hover".into(), "#504945".into()),
            ("color_bg_info".into(), "#1E3235".into()),
            ("color_bg_primary".into(), "#282828".into()),
            ("color_bg_secondary".into(), "#1D2021".into()),
            ("color_bg_success".into(), "#2B3A1F".into()),
            ("color_bg_surface".into(), "#3C3836".into()),
            ("color_bg_warning".into(), "#4A3C1F".into()),
            ("color_border".into(), "#504945".into()),
            ("color_database".into(), "#FABD2F".into()),
            ("color_directory".into(), "#83A598".into()),
            ("color_error".into(), "#FB4934".into()),
            ("color_info".into(), "#83A598".into()),
            ("color_nag_blunder".into(), "#FB4934".into()),
            ("color_nag_brilliant".into(), "#83A598".into()),
            ("color_nag_good".into(), "#B8BB26".into()),
            ("color_nag_inaccuracy".into(), "#FABD2F".into()),
            ("color_nag_interesting".into(), "#8EC07C".into()),
            ("color_nag_mistake".into(), "#FE8019".into()),
            ("color_nag_other".into(), "#A89984".into()),
            ("color_overlay".into(), "rgba(0, 0, 0, 0.5)".into()),
            ("color_pgn".into(), "#B8BB26".into()),
            ("color_result_draw".into(), "#A89984".into()),
            ("color_result_win_b".into(), "#FB4934".into()),
            ("color_result_win_w".into(), "#83A598".into()),
            ("color_selection_bg".into(), "#458588".into()),
            (
                "color_selection_bg_soft".into(),
                "rgba(69, 133, 136, 0.25)".into(),
            ),
            ("color_selection_fg".into(), "#000000".into()),
            ("color_separator".into(), "#665C54".into()),
            ("color_success".into(), "#B8BB26".into()),
            ("color_text_comment".into(), "#B0967D".into()),
            ("color_text_error".into(), "#FB4934".into()),
            ("color_text_info".into(), "#83A598".into()),
            ("color_text_muted".into(), "#A89984".into()),
            ("color_text_on_accent".into(), "#282828".into()),
            ("color_text_primary".into(), "#EBDBB2".into()),
            ("color_text_secondary".into(), "#D5C4A1".into()),
            ("color_text_success".into(), "#B8BB26".into()),
            ("color_text_warning".into(), "#FABD2F".into()),
            ("color_warning".into(), "#D79921".into()),
        ]),
    );
    themes
}

fn bundled_board(background: &str) -> BoardStyleConfig {
    BoardStyleConfig {
        background: Some(background.into()),
        background_size: Some("cover".into()),
        ..Default::default()
    }
}

fn bundled_piece_set(name: &str, extension: &str) -> PieceSetConfig {
    let asset =
        |color: &str, piece: &str| Some(format!("/piece/{name}/{color}{piece}.{extension}"));
    PieceSetConfig {
        builtin: None,
        wp: asset("w", "P"),
        wn: asset("w", "N"),
        wb: asset("w", "B"),
        wr: asset("w", "R"),
        wq: asset("w", "Q"),
        wk: asset("w", "K"),
        bp: asset("b", "P"),
        bn: asset("b", "N"),
        bb: asset("b", "B"),
        br: asset("b", "R"),
        bq: asset("b", "Q"),
        bk: asset("b", "K"),
    }
}

use chess_browser_core::{
    parse_square, CbdbGameId, Database, GameDate, GameResult, ListedGame, MaskConstraint,
    MetadataQuery, PgnListedGame,
};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FsEntry {
    pub name: String,
    pub path: String,
    #[serde(rename = "entry_type")]
    pub entry_type: FsEntryType,
    #[serde(rename = "size_bytes")]
    pub size_bytes: Option<u64>,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FavoriteStatus {
    Available,
    Missing,
    Invalid,
    AccessDenied,
}

#[derive(Serialize)]
pub struct FavoriteEntry {
    pub name: String,
    pub path: String,
    #[serde(rename = "entry_type")]
    pub entry_type: FsEntryType,
    pub status: FavoriteStatus,
    pub error: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FsEntryType {
    Directory,
    PgnFile,
    Database,
}

#[derive(Serialize)]
pub struct EntryOperationFailure {
    pub path: String,
    pub message: String,
}

#[derive(Serialize)]
pub struct EntryOperationReport {
    pub succeeded: Vec<String>,
    pub failed: Vec<EntryOperationFailure>,
}

#[derive(Serialize)]
pub struct EntryMoveReport {
    pub moved: Vec<FsEntry>,
    pub failed: Vec<EntryOperationFailure>,
}

#[derive(Serialize)]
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
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GamesQueryDto {
    #[serde(default)]
    pub filter: FilterDto,
    #[serde(default = "default_page_limit")]
    pub limit: u32,
    #[serde(default)]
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

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GamesPageDto {
    pub total: u64,
    pub offset: u64,
    pub games: Vec<GameRecordDto>,
}

/// Snapshot of the shared entity cache for one database path, shown in the
/// properties dialog's Cache section. `estimated_bytes` is a heap
/// approximation and is surfaced with a "~" in the UI.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DbCacheInfoDto {
    pub players_cached: bool,
    pub events_cached: bool,
    pub player_entries: u64,
    pub event_entries: u64,
    pub estimated_bytes: u64,
}

/// Selects a set of games either by explicit ids (user clicks, bounded) or as
/// "all games matching a filter" with optional exclusions, resolved entirely
/// on the backend so huge selections never cross the IPC boundary.
#[derive(Clone, Deserialize)]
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
    /// Resolves the selector into concrete game ids.
    ///
    /// Only used where the caller genuinely needs every id (e.g. transfer
    /// inspection); streaming consumers iterate chunks instead.
    pub fn resolve_ids(
        &self,
        db: &mut Database,
    ) -> Result<Vec<CbdbGameId>, chess_browser_core::ChessBrowserError> {
        match self {
            GameSelectorDto::Ids { ids } => Ok(ids.iter().copied().map(CbdbGameId).collect()),
            GameSelectorDto::AllMatching {
                filter,
                exclude_ids,
            } => {
                let metadata: MetadataQuery = filter
                    .as_deref()
                    .map(filter_to_metadata_query)
                    .unwrap_or_default();
                let board = filter.as_deref().and_then(filter_to_board_filter);
                let mut ids = match &board {
                    None => db.matching_game_ids(&metadata, true)?,
                    Some(board) => db.position_candidate_ids(board, &metadata)?,
                };
                if !exclude_ids.is_empty() {
                    use std::collections::HashSet;
                    let excluded: HashSet<u32> = exclude_ids.iter().copied().collect();
                    ids.retain(|id| !excluded.contains(&id.0));
                }
                Ok(ids)
            }
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SelectionStatsDto {
    pub total: u64,
    pub deletable: u64,
    pub restorable: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameIdsPageDto {
    pub total: u64,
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

pub fn to_dto(g: ListedGame) -> GameRecordDto {
    let date_str = format_date(&g.date);
    let (date_year, date_month, date_day) = match &g.date {
        Some(gd) => (
            gd.year.map(|v| v as i32),
            gd.month.map(|v| v as i32),
            gd.day.map(|v| v as i32),
        ),
        None => (None, None, None),
    };

    GameRecordDto {
        id: g.id.0,
        white: g.white.unwrap_or_default(),
        black: g.black.unwrap_or_default(),
        white_elo: g.white_elo.map(|v| v as i32),
        black_elo: g.black_elo.map(|v| v as i32),
        event: g.event.unwrap_or_default(),
        site: g.site.unwrap_or_default(),
        date: date_str,
        date_year,
        date_month,
        date_day,
        round: g.round.unwrap_or_default(),
        result: game_result_str(&g.result).to_string(),
        moves: g.moves as u32,
        deleted: g.deleted,
    }
}

pub fn pgn_to_dto(g: PgnListedGame) -> GameRecordDto {
    let date_str = format_date(&g.date);
    let (date_year, date_month, date_day) = match &g.date {
        Some(gd) => (
            gd.year.map(|v| v as i32),
            gd.month.map(|v| v as i32),
            gd.day.map(|v| v as i32),
        ),
        None => (None, None, None),
    };

    GameRecordDto {
        id: g.id.0,
        white: g.white.unwrap_or_default(),
        black: g.black.unwrap_or_default(),
        white_elo: g.white_elo.map(|v| v as i32),
        black_elo: g.black_elo.map(|v| v as i32),
        event: g.event.unwrap_or_default(),
        site: g.site.unwrap_or_default(),
        date: date_str,
        date_year,
        date_month,
        date_day,
        round: g.round.unwrap_or_default(),
        result: game_result_str(&g.result).to_string(),
        moves: g.moves,
        deleted: false,
    }
}

pub fn parse_result(s: &str) -> GameResult {
    s.parse().unwrap_or(GameResult::Unknown)
}

pub fn parse_date(s: &str) -> Option<GameDate> {
    GameDate::from_html_string(s)
}

#[derive(Clone, Default, Deserialize)]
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
    pub board_mode: Option<String>,
    pub board_fen: Option<String>,
    pub board_pieces: Option<Vec<BoardPieceDto>>,
}

#[derive(Clone, Deserialize)]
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
            min: range.min.map(|value| value as u16),
            max: range.max.map(|value| value as u16),
        }),
        black_elo: numeric_range(f.black_min_elo, f.black_max_elo).map(|range| RangeFilter {
            min: range.min.map(|value| value as u16),
            max: range.max.map(|value| value as u16),
        }),
        rating_diff: numeric_range(f.min_rating_diff, f.max_rating_diff),
        event: f.event.clone(),
        site: f.site.clone(),
        round: f.round.clone(),
        result,
        date,
        moves: numeric_range(f.min_moves, f.max_moves).map(|range| RangeFilter {
            min: range.min.map(|value| value as u32),
            max: range.max.map(|value| value as u32),
        }),
    }
    .into_metadata_query()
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

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CopyGamesPgnDto {
    pub bytes: usize,
    pub count: usize,
    pub destination: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PasteSourceDto {
    pub count: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PasteResolveDto {
    pub status: String,
    pub report: Option<IngestReportDto>,
    pub sources: Option<PasteSourcesDto>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PasteSourcesDto {
    pub system: PasteSourceDto,
    pub app: PasteSourceDto,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
#[serde(default)]
pub struct Config {
    pub favorites: Vec<String>,
    pub default_directory: Option<String>,
    pub max_history: Option<u32>,
    pub font_size: Option<f64>,
    pub icon_size: Option<String>,
    pub columns: Option<Vec<ColumnConfig>>,
    pub theme_mode: Option<String>,
    pub light_theme: Option<String>,
    pub dark_theme: Option<String>,
    pub themes: Option<HashMap<String, HashMap<String, String>>>,
    pub piece_set: Option<String>,
    pub board_style: Option<String>,
    pub piece_sets: Option<HashMap<String, PieceSetConfig>>,
    pub boards: Option<HashMap<String, BoardStyleConfig>>,
    pub engines: Option<Vec<EngineConfig>>,
    pub max_depth: Option<u32>,
    pub write_eval_policy: Option<String>,
    pub explorer_sort: Option<ExplorerSortConfig>,
    pub game_viewer: Option<GameViewerConfig>,
    pub board_behavior: Option<BoardBehaviorConfig>,
    pub board_animation_duration: Option<u32>,
    pub keybindings: HashMap<String, Vec<String>>,
}

impl Default for Config {
    fn default() -> Self {
        let mut piece_sets = HashMap::new();
        piece_sets.insert(
            "cburnett".into(),
            PieceSetConfig {
                builtin: Some("cburnett".into()),
                ..Default::default()
            },
        );
        for (name, extension) in [
            ("alpha", "svg"),
            ("chessbase", "png"),
            ("companion", "svg"),
            ("fresca", "svg"),
            ("merida", "svg"),
        ] {
            piece_sets.insert(name.into(), bundled_piece_set(name, extension));
        }
        let mut boards = HashMap::new();
        boards.insert(
            "brown".into(),
            BoardStyleConfig {
                builtin: Some("brown".into()),
                ..Default::default()
            },
        );
        boards.insert(
            "blue-marble".into(),
            bundled_board("/boards/blue-marble.jpg"),
        );
        boards.insert(
            "green-plastic".into(),
            bundled_board("/boards/green-plastic.png"),
        );
        boards.insert("maple".into(), bundled_board("/boards/maple.jpg"));
        boards.insert("metal".into(), bundled_board("/boards/metal.jpg"));
        boards.insert("wood".into(), bundled_board("/boards/wood.jpg"));
        Self {
            favorites: Vec::new(),
            default_directory: None,
            max_history: Some(100),
            font_size: Some(0.95),
            icon_size: Some("medium".into()),
            columns: None,
            theme_mode: Some("system".into()),
            light_theme: None,
            dark_theme: None,
            themes: Some(default_themes()),
            piece_set: Some("cburnett".into()),
            board_style: Some("brown".into()),
            piece_sets: Some(piece_sets),
            boards: Some(boards),
            engines: None,
            max_depth: Some(18),
            write_eval_policy: Some("never".into()),
            explorer_sort: Some(ExplorerSortConfig::default()),
            game_viewer: Some(GameViewerConfig::default()),
            board_behavior: Some(BoardBehaviorConfig::default()),
            board_animation_duration: Some(150),
            keybindings: default_keybindings(),
        }
    }
}

/// The on-disk representation. Keep this separate from the Tauri DTO because
/// TOML is snake_case while the frontend contract is camelCase.
#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct ConfigFile {
    pub favorites: Vec<String>,
    pub default_directory: Option<String>,
    pub max_history: Option<u32>,
    pub font_size: Option<f64>,
    pub icon_size: Option<String>,
    pub columns: Option<Vec<ColumnConfigFile>>,
    pub theme_mode: Option<String>,
    pub light_theme: Option<String>,
    pub dark_theme: Option<String>,
    pub themes: Option<HashMap<String, HashMap<String, String>>>,
    pub piece_set: Option<String>,
    pub board_style: Option<String>,
    pub piece_sets: Option<HashMap<String, PieceSetConfigFile>>,
    pub boards: Option<HashMap<String, BoardStyleConfigFile>>,
    pub engines: Option<Vec<EngineConfigFile>>,
    pub max_depth: Option<u32>,
    pub write_eval_policy: Option<String>,
    pub explorer_sort: Option<ExplorerSortConfigFile>,
    pub game_viewer: Option<GameViewerConfigFile>,
    pub board_behavior: Option<BoardBehaviorConfigFile>,
    pub board_animation_duration: Option<u32>,
    pub keybindings: HashMap<String, Vec<String>>,
}

impl Default for ConfigFile {
    fn default() -> Self {
        Self::from(&Config::default())
    }
}

pub fn default_keybindings() -> HashMap<String, Vec<String>> {
    let mut bindings = HashMap::new();
    macro_rules! bind {
        ($id:literal => [$($key:literal),* $(,)?]) => {
            bindings.insert($id.into(), vec![$($key.into()),*]);
        };
    }
    bind!("game.save" => ["Primary+S"]);
    bind!("game.copy" => ["Primary+C"]);
    bind!("game.paste" => ["Primary+V"]);
    bind!("game.undo" => ["Primary+Z"]);
    bind!("game.redo" => ["Primary+Shift+Z", "Primary+Y"]);
    bind!("game.play-pause" => ["P"]);
    bind!("game.edit-metadata" => ["F2"]);
    bind!("game.clear-annotations" => []);
    bind!("game.paste-as-mainline" => []);
    bind!("game.paste-as-variation" => []);
    bind!("game.cancel-paste" => []);
    bind!("game.save-confirm" => []);
    bind!("game-transfer.confirm" => []);
    bind!("game-transfer.cancel" => []);
    bind!("game-transfer.abort" => []);
    bind!("move.advance" => ["ArrowRight", "J"]);
    bind!("move.advance-mainline" => ["Shift+ArrowRight"]);
    bind!("move.back" => ["ArrowLeft", "K"]);
    bind!("move.first" => ["ArrowUp"]);
    bind!("move.last" => ["ArrowDown"]);
    bind!("move.insert" => []);
    bind!("move.insert-mainline" => []);
    bind!("move.insert-variation" => []);
    bind!("move.insert-engine-move" => ["Space"]);
    bind!("move.insert-engine-move-mainline" => []);
    bind!("move.insert-engine-move-variation" => []);
    bind!("move.jump-to-ply" => []);
    bind!("move.user-move" => []);
    bind!("move.promote-pawn" => []);
    bind!("move.cancel-promotion" => []);
    bind!("move.cancel-insert" => []);
    bind!("game.dismiss-menus" => ["Escape"]);
    bind!("game.edit-comment" => []);
    bind!("game.edit-annotations" => []);
    bind!("game.remove-comment" => []);
    bind!("game.remove-drawings" => []);
    bind!("game.delete-variation" => []);
    bind!("game.promote-variation" => []);
    bind!("game.delete-from-here" => []);
    bind!("game.toggle-clocks-hidden" => []);
    bind!("game.toggle-clocks-seconds" => []);
    bind!("game.toggle-clocks-fractional" => []);
    bind!("board.flip" => ["F"]);
    bind!("board.toggle-drawings" => ["D"]);
    bind!("board.toggle-nav" => ["N"]);
    bind!("board.change-drawings" => []);
    bind!("board.open-settings" => []);
    bind!("engine.toggle" => ["L"]);
    bind!("engine.enable" => []);
    bind!("engine.disable" => []);
    bind!("engine.increase-lines" => ["Shift+Plus", "Equals"]);
    bind!("engine.decrease-lines" => ["Minus"]);
    bind!("engine.open-pane" => []);
    bind!("engine.close-pane" => []);
    bind!("engine.toggle-pane" => ["Primary+E"]);
    bind!("engine.toggle-pause" => ["Shift+L"]);
    bind!("engine.open-settings" => []);
    bind!("variation.select" => []);
    bind!("variation.previous" => ["ArrowUp", "K"]);
    bind!("variation.next" => ["ArrowDown", "J"]);
    bind!("variation.confirm" => ["ArrowRight", "Enter"]);
    bind!("variation.cancel" => ["ArrowLeft"]);
    bind!("move-edit.save" => ["Primary+Enter"]);
    bind!("annotations.clear.confirm" => ["Primary+Enter"]);
    bind!("context-menu.dismiss" => ["Escape"]);
    bind!("board-filter.clear-palette" => ["Escape"]);
    bind!("explorer.select-next" => ["ArrowDown", "J"]);
    bind!("explorer.select-previous" => ["ArrowUp", "K"]);
    bind!("explorer.activate" => ["Enter"]);
    bind!("explorer.clear-selection" => ["Escape"]);
    bind!("explorer.select-all" => ["Primary+A"]);
    bind!("explorer.navigate-back" => ["Backspace"]);
    bind!("explorer.go-up" => ["Alt+ArrowUp"]);
    bind!("game.new-game" => ["Primary+N"]);
    bind!("app.open-settings" => ["Primary+,"]);
    bind!("explorer.focus-address" => ["Primary+L"]);
    bind!("explorer.open-clipboard" => ["Alt+C"]);
    bind!("explorer.focus-favorites" => ["Primary+1"]);
    bind!("explorer.focus-items" => ["Primary+2"]);
    bind!("explorer.favorite-select-next" => ["ArrowDown", "J"]);
    bind!("explorer.favorite-select-previous" => ["ArrowUp", "K"]);
    bind!("app.toggle-keybindings" => ["F1"]);
    bind!("explorer.new-database" => []);
    bind!("explorer.new-pgn-database" => []);
    bind!("explorer.new-folder" => []);
    bind!("explorer.delete" => ["Delete"]);
    bind!("explorer.rename" => ["F2"]);
    bind!("explorer.refresh" => ["F5"]);
    bind!("explorer.open-new-window" => ["Alt+Enter"]);
    bind!("explorer.purge-deleted" => []);
    bind!("explorer.toggle-favorite" => []);
    bind!("explorer.open-properties" => []);
    bind!("explorer.import-confirm" => []);
    bind!("explorer.import-cancel" => []);
    bind!("explorer.import-abort" => []);
    bind!("explorer.sort-by-name" => []);
    bind!("explorer.sort-by-type" => []);
    bind!("explorer.sort-by-size" => []);
    bind!("explorer.sort-ascending" => []);
    bind!("explorer.sort-descending" => []);
    bind!("explorer.extend-selection-down" => ["Shift+ArrowDown", "Shift+J"]);
    bind!("explorer.extend-selection-up" => ["Shift+ArrowUp", "Shift+K"]);
    bind!("db.focus-games" => ["Primary+3"]);
    bind!("table.select-row" => []);
    bind!("table.range-select" => []);
    bind!("table.toggle-select" => []);
    bind!("table.select-next" => ["ArrowDown", "J"]);
    bind!("table.select-previous" => ["ArrowUp", "K"]);
    bind!("table.select-first" => ["Home"]);
    bind!("table.select-last" => ["End"]);
    bind!("table.extend-selection-down" => ["Shift+J"]);
    bind!("table.extend-selection-up" => ["Shift+K"]);
    bind!("table.extend-selection-first" => ["Shift+Home"]);
    bind!("table.extend-selection-last" => ["Shift+End"]);
    bind!("table.page-up" => ["PageUp"]);
    bind!("table.page-down" => ["PageDown"]);
    bind!("table.activate" => ["Enter"]);
    bind!("table.clear-selection" => ["Escape"]);
    bind!("table.select-all" => ["Primary+A"]);
    bind!("table.copy" => ["Primary+C"]);
    bind!("table.paste" => ["Primary+V"]);
    bind!("table.delete" => ["Delete"]);
    bind!("address.navigate" => ["Enter"]);
    bind!("entity-search.submit" => ["Enter"]);
    bind!("name-dialog.submit" => ["Enter"]);
    bind!("db.toggle-filter" => ["Alt+F"]);
    bind!("db.clear-filter" => []);
    bind!("db.append-to-scratch" => []);
    bind!("db.delete-games" => []);
    bind!("clipboard.move-games" => []);
    bind!("clipboard.clear-scratch" => []);
    bind!("clipboard.delete-games" => []);
    bind!("dialog.confirm" => []);
    bind!("dialog.cancel" => []);
    bind!("dialog.discard" => []);
    bindings
}

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct PieceSetConfigFile {
    pub builtin: Option<String>,
    pub wp: Option<String>,
    pub wn: Option<String>,
    pub wb: Option<String>,
    pub wr: Option<String>,
    pub wq: Option<String>,
    pub wk: Option<String>,
    pub bp: Option<String>,
    pub bn: Option<String>,
    pub bb: Option<String>,
    pub br: Option<String>,
    pub bq: Option<String>,
    pub bk: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct BoardStyleConfigFile {
    pub builtin: Option<String>,
    pub background: Option<String>,
    pub background_size: Option<String>,
    pub light: Option<String>,
    pub dark: Option<String>,
    #[serde(default)]
    pub squares: HashMap<String, String>,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct ExplorerSortConfigFile {
    pub sort_by: String,
    pub direction: String,
}

impl Default for ExplorerSortConfigFile {
    fn default() -> Self {
        Self {
            sort_by: "type".into(),
            direction: "asc".into(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
#[serde(default)]
pub struct BoardBehaviorConfig {
    #[serde(default = "default_bool_true")]
    pub show_dests: bool,
    #[serde(default = "default_bool_true")]
    pub draggable: bool,
    #[serde(default = "default_bool_true")]
    pub highlight_last_move: bool,
    #[serde(default = "default_bool_true")]
    pub highlight_check: bool,
    #[serde(default = "default_bool_true")]
    pub show_coordinates: bool,
}

impl Default for BoardBehaviorConfig {
    fn default() -> Self {
        Self {
            show_dests: true,
            draggable: true,
            highlight_last_move: true,
            highlight_check: true,
            show_coordinates: true,
        }
    }
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct BoardBehaviorConfigFile {
    #[serde(default = "default_bool_true")]
    pub show_dests: bool,
    #[serde(default = "default_bool_true")]
    pub draggable: bool,
    #[serde(default = "default_bool_true")]
    pub highlight_last_move: bool,
    #[serde(default = "default_bool_true")]
    pub highlight_check: bool,
    #[serde(default = "default_bool_true")]
    pub show_coordinates: bool,
}

impl Default for BoardBehaviorConfigFile {
    fn default() -> Self {
        let defaults = BoardBehaviorConfig::default();
        Self {
            show_dests: defaults.show_dests,
            draggable: defaults.draggable,
            highlight_last_move: defaults.highlight_last_move,
            highlight_check: defaults.highlight_check,
            show_coordinates: defaults.show_coordinates,
        }
    }
}

fn default_bool_true() -> bool {
    true
}

fn default_mouse_wheel() -> String {
    "mainline".into()
}
fn default_board_orientation() -> String {
    "last_used".into()
}
fn default_clock_pane() -> String {
    "when_available".into()
}
fn default_engine_pane() -> String {
    "always".into()
}
fn default_autoplay_interval_ms() -> u32 {
    3000
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct GameViewerConfigFile {
    #[serde(default = "default_mouse_wheel")]
    pub mouse_wheel: String,
    #[serde(default = "default_board_orientation")]
    pub board_orientation: String,
    #[serde(default = "default_clock_pane")]
    pub clock_pane: String,
    #[serde(default = "default_engine_pane")]
    pub engine_pane: String,
    #[serde(default)]
    pub show_navigation_buttons: bool,
    #[serde(default = "default_autoplay_interval_ms")]
    pub autoplay_interval_ms: u32,
}

impl Default for GameViewerConfigFile {
    fn default() -> Self {
        Self {
            mouse_wheel: default_mouse_wheel(),
            board_orientation: default_board_orientation(),
            clock_pane: default_clock_pane(),
            engine_pane: default_engine_pane(),
            show_navigation_buttons: false,
            autoplay_interval_ms: default_autoplay_interval_ms(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
#[serde(default)]
pub struct GameViewerConfig {
    pub mouse_wheel: String,
    pub board_orientation: String,
    pub clock_pane: String,
    pub engine_pane: String,
    pub show_navigation_buttons: bool,
    pub autoplay_interval_ms: u32,
}

impl Default for GameViewerConfig {
    fn default() -> Self {
        Self {
            mouse_wheel: default_mouse_wheel(),
            board_orientation: default_board_orientation(),
            clock_pane: default_clock_pane(),
            engine_pane: default_engine_pane(),
            show_navigation_buttons: false,
            autoplay_interval_ms: default_autoplay_interval_ms(),
        }
    }
}

impl Default for ExplorerSortConfig {
    fn default() -> Self {
        Self {
            sort_by: "type".into(),
            direction: "asc".into(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub struct EngineConfigFile {
    pub name: String,
    pub path: String,
    pub settings: EngineSettingsFile,
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub advanced: HashMap<String, serde_json::Value>,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct EngineSettingsFile {
    pub threads: i64,
    pub hash: i64,
    pub multi_pv: i64,
    pub move_overhead: i64,
    pub ponder: bool,
    pub own_book: bool,
    pub limit_strength: bool,
}

impl Default for EngineSettingsFile {
    fn default() -> Self {
        let defaults = EngineSettings::default();
        Self {
            threads: defaults.threads,
            hash: defaults.hash,
            multi_pv: defaults.multi_pv,
            move_overhead: defaults.move_overhead,
            ponder: defaults.ponder,
            own_book: defaults.own_book,
            limit_strength: defaults.limit_strength,
        }
    }
}

#[derive(Serialize, Deserialize, Clone)]
pub struct ColumnConfigFile {
    pub key: String,
    pub visible: bool,
    pub width: f64,
}

impl From<&Config> for ConfigFile {
    fn from(config: &Config) -> Self {
        Self {
            favorites: config.favorites.clone(),
            default_directory: config.default_directory.clone(),
            max_history: config.max_history,
            font_size: config.font_size,
            icon_size: config.icon_size.clone(),
            columns: config
                .columns
                .as_ref()
                .map(|columns| columns.iter().map(ColumnConfigFile::from).collect()),
            theme_mode: config.theme_mode.clone(),
            light_theme: config.light_theme.clone(),
            dark_theme: config.dark_theme.clone(),
            themes: config.themes.clone(),
            piece_set: config.piece_set.clone(),
            board_style: config.board_style.clone(),
            piece_sets: config.piece_sets.as_ref().map(|sets| {
                sets.iter()
                    .map(|(name, set)| (name.clone(), set.into()))
                    .collect()
            }),
            boards: config.boards.as_ref().map(|boards| {
                boards
                    .iter()
                    .map(|(name, board)| (name.clone(), board.into()))
                    .collect()
            }),
            engines: config
                .engines
                .as_ref()
                .map(|engines| engines.iter().map(EngineConfigFile::from).collect()),
            max_depth: config.max_depth,
            write_eval_policy: config.write_eval_policy.clone(),
            explorer_sort: config
                .explorer_sort
                .as_ref()
                .map(ExplorerSortConfigFile::from),
            game_viewer: config.game_viewer.as_ref().map(GameViewerConfigFile::from),
            board_behavior: config
                .board_behavior
                .as_ref()
                .map(BoardBehaviorConfigFile::from),
            board_animation_duration: config.board_animation_duration,
            keybindings: config.keybindings.clone(),
        }
    }
}

impl From<ConfigFile> for Config {
    fn from(config: ConfigFile) -> Self {
        Self {
            favorites: config.favorites,
            default_directory: config.default_directory,
            max_history: config.max_history,
            font_size: config.font_size,
            icon_size: config.icon_size,
            columns: config
                .columns
                .map(|columns| columns.into_iter().map(ColumnConfig::from).collect()),
            theme_mode: config.theme_mode,
            light_theme: config.light_theme,
            dark_theme: config.dark_theme,
            themes: config.themes,
            piece_set: config.piece_set,
            board_style: config.board_style,
            piece_sets: config.piece_sets.map(|sets| {
                sets.into_iter()
                    .map(|(name, set)| (name, set.into()))
                    .collect()
            }),
            boards: config.boards.map(|boards| {
                boards
                    .into_iter()
                    .map(|(name, board)| (name, board.into()))
                    .collect()
            }),
            engines: config
                .engines
                .map(|engines| engines.into_iter().map(EngineConfig::from).collect()),
            max_depth: config.max_depth,
            write_eval_policy: config.write_eval_policy,
            explorer_sort: config.explorer_sort.map(ExplorerSortConfig::from),
            game_viewer: config.game_viewer.map(GameViewerConfig::from),
            board_behavior: config.board_behavior.map(BoardBehaviorConfig::from),
            board_animation_duration: config.board_animation_duration,
            keybindings: config.keybindings,
        }
    }
}

impl From<&ColumnConfig> for ColumnConfigFile {
    fn from(value: &ColumnConfig) -> Self {
        Self {
            key: value.key.clone(),
            visible: value.visible,
            width: value.width,
        }
    }
}

impl From<ColumnConfigFile> for ColumnConfig {
    fn from(value: ColumnConfigFile) -> Self {
        Self {
            key: value.key,
            visible: value.visible,
            width: value.width,
        }
    }
}

impl From<&PieceSetConfig> for PieceSetConfigFile {
    fn from(value: &PieceSetConfig) -> Self {
        Self {
            builtin: value.builtin.clone(),
            wp: value.wp.clone(),
            wn: value.wn.clone(),
            wb: value.wb.clone(),
            wr: value.wr.clone(),
            wq: value.wq.clone(),
            wk: value.wk.clone(),
            bp: value.bp.clone(),
            bn: value.bn.clone(),
            bb: value.bb.clone(),
            br: value.br.clone(),
            bq: value.bq.clone(),
            bk: value.bk.clone(),
        }
    }
}

impl From<PieceSetConfigFile> for PieceSetConfig {
    fn from(value: PieceSetConfigFile) -> Self {
        Self {
            builtin: value.builtin,
            wp: value.wp,
            wn: value.wn,
            wb: value.wb,
            wr: value.wr,
            wq: value.wq,
            wk: value.wk,
            bp: value.bp,
            bn: value.bn,
            bb: value.bb,
            br: value.br,
            bq: value.bq,
            bk: value.bk,
        }
    }
}

impl From<&BoardStyleConfig> for BoardStyleConfigFile {
    fn from(value: &BoardStyleConfig) -> Self {
        Self {
            builtin: value.builtin.clone(),
            background: value.background.clone(),
            background_size: value.background_size.clone(),
            light: value.light.clone(),
            dark: value.dark.clone(),
            squares: value.squares.clone(),
        }
    }
}

impl From<BoardStyleConfigFile> for BoardStyleConfig {
    fn from(value: BoardStyleConfigFile) -> Self {
        Self {
            builtin: value.builtin,
            background: value.background,
            background_size: value.background_size,
            light: value.light,
            dark: value.dark,
            squares: value.squares,
        }
    }
}

impl From<&ExplorerSortConfig> for ExplorerSortConfigFile {
    fn from(value: &ExplorerSortConfig) -> Self {
        Self {
            sort_by: value.sort_by.clone(),
            direction: value.direction.clone(),
        }
    }
}

impl From<ExplorerSortConfigFile> for ExplorerSortConfig {
    fn from(value: ExplorerSortConfigFile) -> Self {
        Self {
            sort_by: value.sort_by,
            direction: value.direction,
        }
    }
}

impl From<&GameViewerConfig> for GameViewerConfigFile {
    fn from(value: &GameViewerConfig) -> Self {
        Self {
            mouse_wheel: value.mouse_wheel.clone(),
            board_orientation: value.board_orientation.clone(),
            clock_pane: value.clock_pane.clone(),
            engine_pane: value.engine_pane.clone(),
            show_navigation_buttons: value.show_navigation_buttons,
            autoplay_interval_ms: value.autoplay_interval_ms,
        }
    }
}

impl From<GameViewerConfigFile> for GameViewerConfig {
    fn from(value: GameViewerConfigFile) -> Self {
        Self {
            mouse_wheel: value.mouse_wheel,
            board_orientation: value.board_orientation,
            clock_pane: value.clock_pane,
            engine_pane: value.engine_pane,
            show_navigation_buttons: value.show_navigation_buttons,
            autoplay_interval_ms: value.autoplay_interval_ms,
        }
    }
}

impl From<&BoardBehaviorConfig> for BoardBehaviorConfigFile {
    fn from(value: &BoardBehaviorConfig) -> Self {
        Self {
            show_dests: value.show_dests,
            draggable: value.draggable,
            highlight_last_move: value.highlight_last_move,
            highlight_check: value.highlight_check,
            show_coordinates: value.show_coordinates,
        }
    }
}

impl From<BoardBehaviorConfigFile> for BoardBehaviorConfig {
    fn from(value: BoardBehaviorConfigFile) -> Self {
        Self {
            show_dests: value.show_dests,
            draggable: value.draggable,
            highlight_last_move: value.highlight_last_move,
            highlight_check: value.highlight_check,
            show_coordinates: value.show_coordinates,
        }
    }
}

impl From<&EngineConfig> for EngineConfigFile {
    fn from(value: &EngineConfig) -> Self {
        Self {
            name: value.name.clone(),
            path: value.path.clone(),
            settings: (&value.settings).into(),
            advanced: value.advanced.clone(),
        }
    }
}

impl From<EngineConfigFile> for EngineConfig {
    fn from(value: EngineConfigFile) -> Self {
        Self {
            name: value.name,
            path: value.path,
            settings: value.settings.into(),
            advanced: value.advanced,
        }
    }
}

impl From<&EngineSettings> for EngineSettingsFile {
    fn from(value: &EngineSettings) -> Self {
        Self {
            threads: value.threads,
            hash: value.hash,
            multi_pv: value.multi_pv,
            move_overhead: value.move_overhead,
            ponder: value.ponder,
            own_book: value.own_book,
            limit_strength: value.limit_strength,
        }
    }
}

impl From<EngineSettingsFile> for EngineSettings {
    fn from(value: EngineSettingsFile) -> Self {
        Self {
            threads: value.threads,
            hash: value.hash,
            multi_pv: value.multi_pv,
            move_overhead: value.move_overhead,
            ponder: value.ponder,
            own_book: value.own_book,
            limit_strength: value.limit_strength,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct PieceSetConfig {
    pub builtin: Option<String>,
    pub wp: Option<String>,
    pub wn: Option<String>,
    pub wb: Option<String>,
    pub wr: Option<String>,
    pub wq: Option<String>,
    pub wk: Option<String>,
    pub bp: Option<String>,
    pub bn: Option<String>,
    pub bb: Option<String>,
    pub br: Option<String>,
    pub bq: Option<String>,
    pub bk: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct BoardStyleConfig {
    pub builtin: Option<String>,
    pub background: Option<String>,
    pub background_size: Option<String>,
    pub light: Option<String>,
    pub dark: Option<String>,
    #[serde(default)]
    pub squares: HashMap<String, String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StyleCatalog {
    pub piece_sets: Vec<String>,
    pub board_styles: Vec<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigDiagnostic {
    pub category: String,
    pub name: Option<String>,
    pub key: Option<String>,
    pub message: String,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ConfigLoadStatus {
    pub kind: String,
    pub path: String,
    pub message: Option<String>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ConfigLoadResult {
    pub config: Config,
    pub status: ConfigLoadStatus,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
#[serde(default)]
pub struct ExplorerSortConfig {
    pub sort_by: String,
    pub direction: String,
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
#[serde(default)]
pub struct EngineConfig {
    pub name: String,
    pub path: String,
    pub settings: EngineSettings,
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub advanced: HashMap<String, serde_json::Value>,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
#[serde(default)]
pub struct EngineSettings {
    pub threads: i64,
    pub hash: i64,
    pub multi_pv: i64,
    pub move_overhead: i64,
    pub ponder: bool,
    pub own_book: bool,
    pub limit_strength: bool,
}

impl Default for EngineSettings {
    fn default() -> Self {
        Self {
            threads: 4,
            hash: 128,
            multi_pv: 1,
            move_overhead: 10,
            ponder: false,
            own_book: true,
            limit_strength: false,
        }
    }
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ColumnConfig {
    pub key: String,
    pub visible: bool,
    pub width: f64,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ImportProgressDto {
    pub phase: String,
    pub file_index: usize,
    pub total_files: usize,
    pub file: String,
    pub completed: u64,
    pub total: Option<u64>,
    pub completed_work: u64,
    pub total_work: u64,
    pub games_added: u32,
    pub games_restored: u32,
    pub games_skipped: u32,
    pub error_count: usize,
    pub errors: Vec<(usize, String)>,
    pub error: Option<String>,
}

#[derive(Deserialize)]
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

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TransferInspectionDto {
    pub source_ids: Vec<u32>,
    pub count: u32,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IngestReportDto {
    pub file: String,
    pub games_added: u32,
    pub games_restored: u32,
    pub games_skipped: u32,
    pub errors: Vec<(usize, String)>,
    pub error: Option<String>,
}

#[derive(Serialize)]
pub struct MoveResultDto {
    pub fen: String,
    pub turn_color: String,
    pub is_check: bool,
    pub legal_moves: std::collections::HashMap<String, Vec<String>>,
    pub san: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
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

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveGameRequest {
    pub game_id: u32,
    pub initial_comment: Option<String>,
    #[serde(default)]
    pub initial_tags: Vec<chess_browser_core::CommentTag>,
    pub annotations: Vec<chess_browser_core::AnnotatedMove>,
    pub tags: SaveGameTagsDto,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CopyGameRequest {
    pub game_id: u32,
    pub initial_fen: String,
    pub initial_comment: Option<String>,
    #[serde(default)]
    pub initial_tags: Vec<chess_browser_core::CommentTag>,
    pub annotations: Vec<chess_browser_core::AnnotatedMove>,
    pub tags: SaveGameTagsDto,
}

#[derive(Deserialize)]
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

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum PasteOutcomeDto {
    Applied {
        data: Box<chess_browser_core::GameViewData>,
    },
    Conflict {
        ply: usize,
        buffer_san: String,
        pasted_san: String,
        can_insert_variation: bool,
    },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateGameRequest {
    pub initial_fen: String,
    pub initial_comment: Option<String>,
    #[serde(default)]
    pub initial_tags: Vec<chess_browser_core::CommentTag>,
    pub annotations: Vec<chess_browser_core::AnnotatedMove>,
    pub tags: SaveGameTagsDto,
}

#[derive(Clone, Serialize)]
pub struct GamesChangedDto {
    pub path: String,
}

#[derive(Serialize)]
pub struct PgnErrorDto {
    pub section: usize,
    pub message: String,
}

#[derive(Serialize)]
pub struct PgnListGamesDto {
    pub games: Vec<GameRecordDto>,
    pub errors: Vec<PgnErrorDto>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipboardSourceDto {
    pub status: String,
    pub games: Vec<GameRecordDto>,
    pub errors: Vec<PgnErrorDto>,
    pub error: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipboardDbDto {
    pub system: ClipboardSourceDto,
    pub scratch: ClipboardSourceDto,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipboardWriteBackDto {
    pub write_back_failed: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipboardMoveDto {
    pub moved: u32,
    pub write_back_failed: bool,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipboardChangedDto {
    pub pane: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FilePropertiesDto {
    pub name: String,
    pub path: String,
    pub entry_type: String,
    pub size_bytes: u64,
    pub created_at: Option<u64>,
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
    pub deleted_games: u64,
    #[serde(default)]
    pub storage: Vec<StorageEntryDto>,
    #[serde(default)]
    pub compression: Option<CompressionStatsDto>,
    /// Games queued for incremental re-indexing.
    #[serde(default)]
    pub pending_edits: u64,
    /// Tombstoned postings awaiting physical pruning by compaction.
    #[serde(default)]
    pub tombstones: u64,
    /// Operation kind found unfinished in the journal, if any.
    #[serde(default)]
    pub journal_pending_op: Option<String>,
    #[serde(default)]
    pub filters: Vec<FilterCoverageDto>,
    #[serde(default)]
    pub integrity_problems: Vec<IntegrityProblemDto>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ComponentVersionDto {
    pub name: String,
    pub version: u16,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageEntryDto {
    pub name: String,
    pub size_bytes: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CompressionStatsDto {
    pub records: u64,
    pub compressed_records: u64,
    pub stored_bytes: u64,
    pub uncompressed_bytes: u64,
    /// Precomputed on the backend: `uncompressed_bytes - stored_bytes`. The
    /// frontend must treat these as plain numbers — serde never emits Rust
    /// methods, only fields.
    pub saved_bytes: u64,
    /// Saved fraction as a whole percentage, 0–100.
    pub ratio_percent: u32,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FilterCoverageDto {
    pub index: String,
    pub segments_with_filter: u64,
    pub total_segments: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IntegrityProblemDto {
    pub file: String,
    pub problem: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VerifyReportDto {
    pub files: Vec<VerifyFileDto>,
    pub records_checked: u64,
    pub idx_entries_checked: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VerifyFileDto {
    pub path: String,
    pub ok: bool,
    pub problem: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CompactionResultDto {
    pub indexes: Vec<IndexCompactionDto>,
    pub tombstones_cleared: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IndexCompactionDto {
    pub name: String,
    pub segments_before: usize,
    pub segments_after: usize,
    pub bytes_before: u64,
    pub bytes_after: u64,
    pub merged: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MigrationResultDto {
    /// True when the database was upgraded; false when already current.
    pub migrated: bool,
    pub from_version: u16,
    /// Present when `migrated` is true.
    pub report: Option<MigrationReportDto>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MigrationReportDto {
    pub files_scanned: usize,
    pub game_records_rewritten: u64,
    pub files_rewritten: usize,
    pub bytes_written: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportedFileDto {
    pub name: String,
    pub path: String,
    pub exists: bool,
    pub size_bytes: Option<u64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IndexDto {
    pub name: String,
    pub size_bytes: u64,
    /// Number of on-disk segments the index is spread across.
    pub segment_count: u32,
    /// True when a dirty marker says this index must be rebuilt before its
    /// next query.
    pub dirty: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UciOptionDto {
    pub name: String,
    #[serde(rename = "type")]
    pub option_type: String,
    pub default: Option<serde_json::Value>,
    pub min: Option<i64>,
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

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineHandshakeDto {
    pub name: String,
    pub author: Option<String>,
    pub options: Vec<UciOptionDto>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct EngineLineDto {
    pub pv: Vec<String>,
    pub uci_pv: Vec<String>,
    pub score_cp: Option<i32>,
    pub score_mate: Option<i32>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct EngineInfoDto {
    pub fen: String,
    pub depth: u32,
    pub max_depth_reached: bool,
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
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct TaskProgressDto {
    pub current: u64,
    pub total: Option<u64>,
    pub message: String,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct TaskTransferSourceDto {
    pub name: String,
    pub count: u32,
}

/// Structured content shown while a task awaits confirmation, so the Tasks
/// pane can render the same summary the old dialogs did.
#[derive(Serialize, Clone)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum TaskPayloadDto {
    ImportPgn { files: Vec<String> },
    #[serde(rename_all = "camelCase")]
    GameTransfer {
        sources: Vec<TaskTransferSourceDto>,
        destination_name: String,
        destination_kind: String,
    },
}

#[derive(Serialize, Clone, Copy, PartialEq, Eq, Debug)]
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
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct TaskDto {
    pub id: u64,
    /// Machine-readable kind: `import-pgn`, `import-transfer`, `verify`,
    /// `verify-deep`, `migrate`, `compact`, `vacuum`, `reindex`, `purge`,
    /// `delete-games`, `restore-games`.
    pub kind: String,
    pub title: String,
    pub target_path: Option<String>,
    pub target_name: String,
    pub status: TaskStatusDto,
    pub cancellable: bool,
    /// Unix epoch milliseconds.
    pub created_at: u64,
    pub started_at: Option<u64>,
    pub ended_at: Option<u64>,
    /// Deadline for the awaiting-confirmation auto-confirm countdown.
    pub auto_confirm_deadline: Option<u64>,
    pub payload: Option<TaskPayloadDto>,
    pub progress: Option<TaskProgressDto>,
    pub result: Option<serde_json::Value>,
    pub error: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Regression guard: the properties dialog renders compression numbers
    /// directly from serialized fields. Derived values must therefore be
    /// emitted as JSON fields, never as Rust-only methods.
    #[test]
    fn compression_stats_serialize_derived_fields() {
        let stats = CompressionStatsDto {
            records: 3,
            compressed_records: 1,
            stored_bytes: 542,
            uncompressed_bytes: 708,
            saved_bytes: 166,
            ratio_percent: 23,
        };
        let json = serde_json::to_value(&stats).unwrap();
        assert_eq!(json["records"], 3);
        assert_eq!(json["compressedRecords"], 1);
        assert_eq!(json["storedBytes"], 542);
        assert_eq!(json["uncompressedBytes"], 708);
        assert_eq!(json["savedBytes"], 166);
        assert_eq!(json["ratioPercent"], 23);
    }
}
