use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use chess_browser_core::{
    Color, GameDate, GameResult, ListedGame, MaskConstraint, PieceType, parse_square,
};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FsEntry {
    pub name: String,
    pub path: String,
    #[serde(rename = "entry_type")]
    pub entry_type: FsEntryType,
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
    match r {
        Some(GameResult::WhiteWins) => "1-0",
        Some(GameResult::BlackWins) => "0-1",
        Some(GameResult::Draw) => "1/2-1/2",
        _ => "*",
    }
}

pub fn format_date(d: &Option<GameDate>) -> String {
    match d {
        Some(gd) => {
            let y = gd
                .year
                .map(|v| format!("{v:04}"))
                .unwrap_or_else(|| "????".into());
            let m = gd
                .month
                .map(|v| format!("{v:02}"))
                .unwrap_or_else(|| "??".into());
            let day = gd
                .day
                .map(|v| format!("{v:02}"))
                .unwrap_or_else(|| "??".into());
            format!("{y}.{m}.{day}")
        }
        None => "????.??.??".into(),
    }
}

pub fn to_dto(g: ListedGame) -> GameRecordDto {
    let date_str = format_date(&g.date);
    let (date_year, date_month, date_day) = match &g.date {
        Some(gd) => (gd.year.map(|v| v as i32), gd.month.map(|v| v as i32), gd.day.map(|v| v as i32)),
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

pub fn parse_result(s: &str) -> GameResult {
    match s.trim() {
        "1-0" => GameResult::WhiteWins,
        "0-1" => GameResult::BlackWins,
        "1/2-1/2" => GameResult::Draw,
        _ => GameResult::Unknown,
    }
}

pub fn parse_date(s: &str) -> Option<GameDate> {
    let parts: Vec<&str> = s.splitn(3, '-').collect();
    let year = parts.first().and_then(|p| p.parse::<u16>().ok());
    let month = parts.get(1).and_then(|p| p.parse::<u8>().ok());
    let day = parts.get(2).and_then(|p| p.parse::<u8>().ok());
    if year.is_some() || month.is_some() || day.is_some() {
        Some(GameDate { year, month, day })
    } else {
        None
    }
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
    use chess_browser_core::{PlayerFilter, RangeFilter};
    let mut q = chess_browser_core::MetadataQuery::default();

    if let Some(ref p) = f.player {
        if !p.is_empty() {
            q.player = Some(PlayerFilter {
                name: p.clone(),
                color: None,
            });
        }
    }

    if let Some(ref w) = f.white {
        if !w.is_empty() {
            q.white = Some(w.clone());
        }
    }
    if let Some(ref b) = f.black {
        if !b.is_empty() {
            q.black = Some(b.clone());
        }
    }
    q.ignore_colors = f.ignore_colors;

    q.white_elo = match (f.white_min_elo, f.white_max_elo) {
        (None, None) => None,
        (min, max) => Some(RangeFilter {
            min: min.map(|v| v as u16),
            max: max.map(|v| v as u16),
        }),
    };

    q.black_elo = match (f.black_min_elo, f.black_max_elo) {
        (None, None) => None,
        (min, max) => Some(RangeFilter {
            min: min.map(|v| v as u16),
            max: max.map(|v| v as u16),
        }),
    };

    q.rating_diff = match (f.min_rating_diff, f.max_rating_diff) {
        (None, None) => None,
        (min, max) => Some(RangeFilter { min, max }),
    };

    if let Some(ref e) = f.event {
        if !e.is_empty() {
            q.event = Some(e.clone());
        }
    }
    if let Some(ref s) = f.site {
        if !s.is_empty() {
            q.site = Some(s.clone());
        }
    }
    if let Some(ref r) = f.round {
        if !r.is_empty() {
            q.round = Some(r.clone());
        }
    }

    q.moves = match (f.min_moves, f.max_moves) {
        (None, None) => None,
        (min, max) => Some(RangeFilter {
            min: min.map(|v| v as u32),
            max: max.map(|v| v as u32),
        }),
    };

    if let Some(ref results) = f.results {
        if results.len() == 1 {
            q.result = Some(parse_result(&results[0]));
        }
    }

    if let Some(ref from) = f.date_from {
        q.date = Some(chess_browser_core::RangeFilter {
            min: parse_date(from),
            max: f.date_to.as_ref().and_then(|t| parse_date(t)),
        });
    } else if let Some(ref to) = f.date_to {
        q.date = Some(chess_browser_core::RangeFilter {
            min: None,
            max: parse_date(to),
        });
    }

    q
}

pub fn filter_to_board_filter(f: &FilterDto) -> Option<chess_browser_core::BoardFilter> {
    match f.board_mode.as_deref() {
        Some("exact") => f.board_fen.as_ref().filter(|fen| !fen.is_empty()).map(|fen| chess_browser_core::BoardFilter::Exact(fen.clone())),
        Some("mask") => f.board_pieces.as_ref().map(|pieces| {
            chess_browser_core::BoardFilter::Mask(
                pieces
                    .iter()
                    .filter_map(|p| {
                        let color = match p.color.to_lowercase().as_str() {
                            "white" => Color::White,
                            "black" => Color::Black,
                            _ => return None,
                        };
                        let piece = match p.piece.to_lowercase().as_str() {
                            "king" => PieceType::King,
                            "queen" => PieceType::Queen,
                            "rook" => PieceType::Rook,
                            "bishop" => PieceType::Bishop,
                            "knight" => PieceType::Knight,
                            "pawn" | "" => PieceType::Pawn,
                            _ => return None,
                        };
                        let square = parse_square(&p.square)?;
                        Some(MaskConstraint { piece, color, square })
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

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct Config {
    pub favorites: Vec<String>,
    pub default_directory: Option<String>,
    pub max_history: Option<u32>,
    pub board_animation_duration: Option<u32>,
    pub font_size: Option<f64>,
    pub icon_size: Option<String>,
    pub columns: Option<Vec<ColumnConfig>>,
    pub theme_mode: Option<String>,
    pub light_theme: Option<String>,
    pub dark_theme: Option<String>,
    pub themes: Option<HashMap<String, HashMap<String, String>>>,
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
    pub index: usize,
    pub total: usize,
    pub file: String,
    pub games_added: u32,
    pub games_restored: u32,
    pub games_skipped: u32,
    pub errors: Vec<(usize, String)>,
    pub error: Option<String>,
    pub done: bool,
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
        let opt = |s: Option<String>| {
            s.map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
        };
        chess_browser_core::GameTags {
            white: opt(self.white),
            black: opt(self.black),
            white_elo: self.white_elo,
            black_elo: self.black_elo,
            event: opt(self.event),
            site: opt(self.site),
            date: self.date.and_then(|d| d.trim().parse::<GameDate>().ok()),
            round: opt(self.round),
            result: self.result.and_then(|r| r.trim().parse::<GameResult>().ok()),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveGameRequest {
    pub game_id: u32,
    pub initial_comment: Option<String>,
    pub annotations: Vec<chess_browser_core::AnnotatedMove>,
    pub tags: SaveGameTagsDto,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CopyGameRequest {
    pub game_id: u32,
    pub initial_fen: String,
    pub initial_comment: Option<String>,
    pub annotations: Vec<chess_browser_core::AnnotatedMove>,
    pub tags: SaveGameTagsDto,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PasteGameRequest {
    pub game_id: u32,
    pub initial_fen: String,
    pub initial_comment: Option<String>,
    pub annotations: Vec<chess_browser_core::AnnotatedMove>,
    pub tags: SaveGameTagsDto,
    pub pgn: String,
    pub mode: Option<String>,
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum PasteOutcomeDto {
    Applied { data: chess_browser_core::GameViewData },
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
