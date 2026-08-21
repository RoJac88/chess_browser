use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use chess_browser_core::{
    parse_square, GameDate, GameResult, ListedGame, MaskConstraint, PgnListedGame,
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

#[derive(Deserialize)]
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

#[derive(Deserialize)]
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
        let mut boards = HashMap::new();
        boards.insert(
            "brown".into(),
            BoardStyleConfig {
                builtin: Some("brown".into()),
                ..Default::default()
            },
        );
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
            themes: None,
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
    bind!("game.play-pause" => []);
    bind!("game.edit-metadata" => []);
    bind!("game.clear-annotations" => []);
    bind!("move.advance" => ["ArrowRight", "J"]);
    bind!("move.advance-mainline" => []);
    bind!("move.back" => ["ArrowLeft", "K"]);
    bind!("move.first" => ["ArrowUp"]);
    bind!("move.last" => ["ArrowDown"]);
    bind!("move.insert" => []);
    bind!("move.insert-mainline" => []);
    bind!("move.insert-variation" => []);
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
    bind!("board.flip" => []);
    bind!("board.toggle-drawings" => []);
    bind!("board.toggle-nav" => ["N"]);
    bind!("board.change-drawings" => []);
    bind!("board.open-settings" => []);
    bind!("engine.toggle" => []);
    bind!("engine.toggle-pause" => []);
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
    bind!("explorer.select-next" => ["ArrowDown"]);
    bind!("explorer.select-previous" => ["ArrowUp"]);
    bind!("explorer.activate" => ["Enter"]);
    bind!("explorer.clear-selection" => ["Escape"]);
    bind!("explorer.select-all" => ["Primary+A"]);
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
    bind!("db.toggle-filter" => []);
    bind!("db.clear-filter" => []);
    bind!("db.new-game" => []);
    bind!("db.open-game" => []);
    bind!("db.copy-games" => []);
    bind!("db.append-to-scratch" => []);
    bind!("db.paste-games" => []);
    bind!("db.delete-games" => []);
    bind!("db.import-games" => []);
    bind!("clipboard.open-game" => []);
    bind!("clipboard.new-game" => []);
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
    pub source_ids: Vec<u32>,
    pub all_games: bool,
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
        data: chess_browser_core::GameViewData,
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
    pub imported_files: Vec<ImportedFileDto>,
    pub indexes: Vec<IndexDto>,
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
    pub lines: Vec<EngineLineDto>,
    pub status: String,
}
