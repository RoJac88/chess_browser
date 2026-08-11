use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use tauri::{Emitter, Manager};

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
struct Config {
    last_opened_directory: Option<String>,
    favorites: Vec<String>,
    sidebar_width: Option<f64>,
}

fn config_path() -> PathBuf {
    dirs::config_dir()
        .expect("Could not determine config directory")
        .join("chess_browser")
        .join("config.toml")
}

fn load_config() -> Config {
    let path = config_path();
    fs::read_to_string(&path)
        .ok()
        .and_then(|content| toml::from_str(&content).ok())
        .unwrap_or_default()
}

fn write_config_file(config: &Config) -> Result<(), String> {
    let path = config_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create config directory: {}", e))?;
    }
    let content =
        toml::to_string(config).map_err(|e| format!("Failed to serialize config: {}", e))?;
    fs::write(&path, content).map_err(|e| format!("Failed to write config: {}", e))?;
    Ok(())
}

use chess_browser_core::{
    BoardFilter, BoardState, Color, Database, EventEntry, GameDate, GameId, GameResult, ListedGame,
    MaskConstraint, MetadataQuery, PgnDatabase, PieceType, PlayerEntry, PlayerFilter, RangeFilter,
    parse_square,
};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CommandError {
    code: String,
    message: String,
}

impl CommandError {
    fn new(code: &str, message: impl Into<String>) -> Self {
        Self { code: code.to_string(), message: message.into() }
    }
}

fn cmd_error(e: chess_browser_core::ChessBrowserError) -> CommandError {
    use chess_browser_core::ChessBrowserError;
    match e {
        ChessBrowserError::IncompatibleVersion { found, supported } => CommandError::new(
            "incompatible_version",
            format!(
                "This database was created by an older version of Chess Browser (version {found}); \
                 this app requires version {supported}. It cannot be opened."
            ),
        ),
        ChessBrowserError::InvalidFormat(msg) => {
            CommandError::new("invalid_database", msg)
        }
        ChessBrowserError::Io(e) => CommandError::new("io_error", e.to_string()),
        other => CommandError::new("error", other.to_string()),
    }
}

struct AppState {
    board_states: Mutex<HashMap<String, BoardStateEntry>>,
    games_cache: Mutex<HashMap<String, String>>,
    pgn_clipboard: Mutex<Option<PgnClipboardSlot>>,
}

/// The app-level clipboard: a scratch file holding the last batch of games
/// that could not be placed on the system clipboard (e.g. because the
/// compositor dropped the content). The fixed file name lets the future
/// clipboard database open it directly.
#[derive(Clone)]
struct PgnClipboardSlot {
    path: PathBuf,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CopyGamesPgnDto {
    bytes: usize,
    count: usize,
    destination: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PasteSourceDto {
    count: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PasteResolveDto {
    status: String,
    report: Option<IngestReportDto>,
    sources: Option<PasteSourcesDto>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PasteSourcesDto {
    system: PasteSourceDto,
    app: PasteSourceDto,
}

#[derive(Serialize, Deserialize, Clone)]
struct BoardStateEntry {
    title: String,
    fen: String,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
struct ImportProgressDto {
    index: usize,
    total: usize,
    file: String,
    games_added: u32,
    games_restored: u32,
    games_skipped: u32,
    errors: Vec<(usize, String)>,
    error: Option<String>,
    done: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct IngestReportDto {
    file: String,
    games_added: u32,
    games_restored: u32,
    games_skipped: u32,
    errors: Vec<(usize, String)>,
    error: Option<String>,
}

#[derive(Serialize)]
pub struct FsEntry {
    name: String,
    path: String,
    #[serde(rename = "entry_type")]
    entry_type: FsEntryType,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FsEntryType {
    Directory,
    PgnFile,
    Database,
}

#[tauri::command]
fn list_directory(path: String) -> Result<Vec<FsEntry>, String> {
    let dir = Path::new(&path);
    if !dir.is_dir() {
        return Err(format!("Not a directory: {}", path));
    }

    let mut entries = Vec::new();
    let read_dir = fs::read_dir(dir).map_err(|e| format!("Failed to read directory: {}", e))?;

    for entry in read_dir {
        let entry = entry.map_err(|e| format!("Failed to read entry: {}", e))?;
        let name = entry.file_name();
        let name = name.to_string_lossy().to_string();

        if name.starts_with('.') {
            continue;
        }

        let entry_path = entry.path();
        let full_path = entry_path.to_string_lossy().to_string();

        if entry_path.is_dir() {
            let is_db = entry_path.join("games.idx").exists()
                && entry_path.join("games.dat").exists();
            entries.push(FsEntry {
                name,
                path: full_path,
                entry_type: if is_db {
                    FsEntryType::Database
                } else {
                    FsEntryType::Directory
                },
            });
        } else if name.ends_with(".pgn") {
            entries.push(FsEntry {
                name,
                path: full_path,
                entry_type: FsEntryType::PgnFile,
            });
        }
    }

    entries.sort_by(|a, b| {
        let order = |ty: &FsEntryType| -> u8 {
            match ty {
                FsEntryType::Database => 0,
                FsEntryType::Directory => 1,
                FsEntryType::PgnFile => 2,
            }
        };
        let cmp = order(&a.entry_type).cmp(&order(&b.entry_type));
        if cmp != std::cmp::Ordering::Equal {
            return cmp;
        }
        a.name.to_lowercase().cmp(&b.name.to_lowercase())
    });

    Ok(entries)
}

#[tauri::command]
fn get_default_directory() -> Result<String, String> {
    dirs::home_dir()
        .map(|p| p.to_string_lossy().to_string())
        .ok_or_else(|| "Could not determine home directory".to_string())
}

#[tauri::command]
async fn open_database(path: String) -> Result<(), CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let db_path = Path::new(&path).to_path_buf();
        if !db_path.is_dir() || !db_path.join("games.dat").exists() {
            return Err(CommandError::new(
                "not_a_database",
                format!("{} is not a chess browser database", path),
            ));
        }
        Database::open(db_path).map(|_| ()).map_err(cmd_error)
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))?
}

#[tauri::command]
fn create_database(parent_path: String, name: String) -> Result<FsEntry, String> {
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err("Database name cannot be empty".to_string());
    }
    if name == "." || name == ".." || name.starts_with('.')
        || name.contains('/') || name.contains('\\')
    {
        return Err(format!("Invalid database name: {}", name));
    }

    let dir = Path::new(&parent_path).join(&name);
    if dir.exists() {
        return Err(format!("{} already exists", name));
    }

    chess_browser_core::Database::open(dir.clone())
        .map_err(|e| format!("Failed to create database: {}", e))?;

    Ok(FsEntry {
        name,
        path: dir.to_string_lossy().to_string(),
        entry_type: FsEntryType::Database,
    })
}

#[tauri::command]
fn create_folder(parent_path: String, name: String) -> Result<FsEntry, String> {
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err("Folder name cannot be empty".to_string());
    }
    if name == "." || name == ".." || name.starts_with('.')
        || name.contains('/') || name.contains('\\')
    {
        return Err(format!("Invalid folder name: {}", name));
    }

    let dir = Path::new(&parent_path).join(&name);
    if dir.exists() {
        return Err(format!("{} already exists", name));
    }

    fs::create_dir(&dir)
        .map_err(|e| format!("Failed to create folder: {}", e))?;

    Ok(FsEntry {
        name,
        path: dir.to_string_lossy().to_string(),
        entry_type: FsEntryType::Directory,
    })
}

// ---------------------------------------------------------------------------
// Game listing
// ---------------------------------------------------------------------------

#[derive(Serialize)]
struct GameRecordDto {
    id: u32,
    white: String,
    black: String,
    white_elo: Option<i32>,
    black_elo: Option<i32>,
    event: String,
    site: String,
    date: String,
    date_year: Option<i32>,
    date_month: Option<i32>,
    date_day: Option<i32>,
    round: String,
    result: String,
    moves: u32,
    deleted: bool,
}

fn game_result_str(r: &Option<GameResult>) -> &str {
    match r {
        Some(GameResult::WhiteWins) => "1-0",
        Some(GameResult::BlackWins) => "0-1",
        Some(GameResult::Draw) => "1/2-1/2",
        _ => "*",
    }
}

fn format_date(d: &Option<GameDate>) -> String {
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

fn to_dto(g: ListedGame) -> GameRecordDto {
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

#[tauri::command]
async fn list_games(
    path: String,
    state: tauri::State<'_, AppState>,
) -> Result<tauri::ipc::Response, CommandError> {
    if let Some(cached) = state.games_cache.lock().unwrap().get(&path) {
        return Ok(tauri::ipc::Response::new(cached.clone()));
    }

    let open_path = Path::new(&path).to_path_buf();
    let games: Vec<GameRecordDto> = tauri::async_runtime::spawn_blocking(move || {
        let db = Database::open(open_path).map_err(cmd_error)?;
        let games = db.list_games().map_err(cmd_error)?;
        Ok(games.into_iter().map(to_dto).collect())
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))??;

    let json = serde_json::to_string(&games)
        .map_err(|e| CommandError::new("serialization_error", format!("Failed to serialize games: {e}")))?;
    state.games_cache.lock().unwrap().insert(path, json.clone());
    Ok(tauri::ipc::Response::new(json))
}

// ---------------------------------------------------------------------------
// Filter games
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FilterDto {
    player: Option<String>,
    white: Option<String>,
    black: Option<String>,
    #[serde(default)]
    ignore_colors: bool,
    white_min_elo: Option<i32>,
    white_max_elo: Option<i32>,
    black_min_elo: Option<i32>,
    black_max_elo: Option<i32>,
    min_rating_diff: Option<i32>,
    max_rating_diff: Option<i32>,
    event: Option<String>,
    site: Option<String>,
    round: Option<String>,
    results: Option<Vec<String>>,
    date_from: Option<String>,
    date_to: Option<String>,
    min_moves: Option<i32>,
    max_moves: Option<i32>,
    board_mode: Option<String>,
    board_fen: Option<String>,
    board_pieces: Option<Vec<BoardPieceDto>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BoardPieceDto {
    piece: String,
    color: String,
    square: String,
}

fn parse_result(s: &str) -> GameResult {
    match s.trim() {
        "1-0" => GameResult::WhiteWins,
        "0-1" => GameResult::BlackWins,
        "1/2-1/2" => GameResult::Draw,
        _ => GameResult::Unknown,
    }
}

fn parse_date(s: &str) -> Option<GameDate> {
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

fn filter_to_metadata_query(f: &FilterDto) -> MetadataQuery {
    let mut q = MetadataQuery::default();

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
        q.date = Some(RangeFilter {
            min: parse_date(from),
            max: f.date_to.as_ref().and_then(|t| parse_date(t)),
        });
    } else if let Some(ref to) = f.date_to {
        q.date = Some(RangeFilter {
            min: None,
            max: parse_date(to),
        });
    }

    q
}

fn filter_to_board_filter(f: &FilterDto) -> Option<BoardFilter> {
    match f.board_mode.as_deref() {
        Some("exact") => f.board_fen.as_ref().filter(|fen| !fen.is_empty()).map(|fen| BoardFilter::Exact(fen.clone())),
        Some("mask") => f.board_pieces.as_ref().map(|pieces| {
            BoardFilter::Mask(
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

#[tauri::command]
async fn filter_games(path: String, filter: FilterDto) -> Result<Vec<GameRecordDto>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut db = Database::open(Path::new(&path).to_path_buf()).map_err(|e| e.to_string())?;
        let query = filter_to_metadata_query(&filter);
        let board = filter_to_board_filter(&filter);
        let games = db.filter_games(&query, board.as_ref()).map_err(|e| e.to_string())?;
        Ok(games.into_iter().map(to_dto).collect())
    })
    .await
    .map_err(|e| format!("Task panicked: {e}"))?
}

// ---------------------------------------------------------------------------
// Players / events listing
// ---------------------------------------------------------------------------

#[tauri::command]
async fn list_players(path: String) -> Result<Vec<PlayerEntry>, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let db = Database::open(Path::new(&path).to_path_buf()).map_err(cmd_error)?;
        db.list_players().map_err(cmd_error)
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))?
}

#[tauri::command]
async fn list_events(path: String) -> Result<Vec<EventEntry>, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let db = Database::open(Path::new(&path).to_path_buf()).map_err(cmd_error)?;
        db.list_events().map_err(cmd_error)
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))?
}

// ---------------------------------------------------------------------------
// Game viewer
// ---------------------------------------------------------------------------

#[derive(Serialize)]
struct MoveResultDto {
    fen: String,
    turn_color: String,
    is_check: bool,
    legal_moves: HashMap<String, Vec<String>>,
    san: String,
}

#[tauri::command]
async fn load_game(path: String, game_id: u32) -> Result<chess_browser_core::GameViewData, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let db = Database::open(Path::new(&path).to_path_buf()).map_err(|e| e.to_string())?;
        chess_browser_core::load_game_view(&db, GameId(game_id)).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("Task panicked: {e}"))?
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SaveGameTagsDto {
    white: Option<String>,
    black: Option<String>,
    white_elo: Option<u16>,
    black_elo: Option<u16>,
    event: Option<String>,
    site: Option<String>,
    date: Option<String>,
    round: Option<String>,
    result: Option<String>,
}

impl SaveGameTagsDto {
    fn into_tags(self) -> chess_browser_core::GameTags {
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
struct SaveGameRequest {
    game_id: u32,
    initial_comment: Option<String>,
    annotations: Vec<chess_browser_core::AnnotatedMove>,
    tags: SaveGameTagsDto,
}

#[tauri::command]
async fn save_game(
    path: String,
    req: SaveGameRequest,
    state: tauri::State<'_, AppState>,
) -> Result<(), CommandError> {
    let save_path = path.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let mut db = Database::open(Path::new(&save_path).to_path_buf()).map_err(cmd_error)?;
        let annotations = chess_browser_core::AnnotatedGame {
            initial_comment: req.initial_comment,
            moves: req.annotations,
        };
        db.save_game(GameId(req.game_id), &req.tags.into_tags(), &annotations)
            .map_err(cmd_error)
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))?
    .map(|()| {
        state.games_cache.lock().unwrap().remove(&path);
    });
    result
}

/// Returns the view of a fresh, empty game (standard start position, no
/// moves, no tags) shown in the "new game" window before anything is saved.
#[tauri::command]
fn new_game_view() -> Result<chess_browser_core::GameViewData, CommandError> {
    let board = BoardState::new(None).map_err(cmd_error)?;
    chess_browser_core::build_game_view(
        0,
        board.fen(),
        &[],
        None,
        &chess_browser_core::GameTags::default(),
    )
    .map_err(cmd_error)
}

// ---------------------------------------------------------------------------
// Copy / paste a game as PGN
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CopyGameRequest {
    game_id: u32,
    initial_fen: String,
    initial_comment: Option<String>,
    annotations: Vec<chess_browser_core::AnnotatedMove>,
    tags: SaveGameTagsDto,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PasteGameRequest {
    game_id: u32,
    initial_fen: String,
    initial_comment: Option<String>,
    annotations: Vec<chess_browser_core::AnnotatedMove>,
    tags: SaveGameTagsDto,
    pgn: String,
    mode: Option<String>,
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum PasteOutcomeDto {
    Applied { data: chess_browser_core::GameViewData },
    Conflict {
        ply: usize,
        buffer_san: String,
        pasted_san: String,
        can_insert_variation: bool,
    },
}

fn paste_error(e: chess_browser_core::ChessBrowserError) -> CommandError {
    let msg = e.to_string();
    if msg.starts_with("Could not parse pasted PGN")
        || msg.starts_with("No moves found")
    {
        CommandError::new("invalid_pgn", msg)
    } else {
        cmd_error(chess_browser_core::ChessBrowserError::Other(msg))
    }
}

/// Serializes the current viewer buffer (including unsaved edits) to canonical
/// PGN text with all header tags. For a saved PGN-backed game the file's
/// custom tags are included; chess-browser-database and unsaved new games
/// carry none.
#[tauri::command]
async fn copy_game_pgn(
    path: String,
    format: String,
    new_game: bool,
    req: CopyGameRequest,
) -> Result<String, CommandError> {
    let copy_path = path.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let raw_tags: Vec<(String, String)> = if format == "pgn" && !new_game {
            PgnDatabase::open(Path::new(&copy_path).to_path_buf())
                .map_err(cmd_error)?
                .get_game_edit(req.game_id)
                .map(|edit| edit.raw_tags)
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let tags = req.tags.into_tags();
        let initial_comment = req.initial_comment.clone();
        let annotations = chess_browser_core::AnnotatedGame {
            initial_comment: initial_comment.clone(),
            moves: req.annotations,
        };
        chess_browser_core::serialize_buffer_to_pgn(
            &raw_tags,
            &tags,
            &req.initial_fen,
            initial_comment.as_deref(),
            &annotations,
        )
        .map_err(cmd_error)
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))?
}

/// Parses `pgn` and merges it into the current viewer buffer. Returns
/// [`PasteOutcomeDto::Applied`] with the new view when the paste is applied
/// directly, or [`PasteOutcomeDto::Conflict`] when the caller must choose how
/// to proceed.
#[tauri::command]
async fn apply_paste_game(req: PasteGameRequest) -> Result<PasteOutcomeDto, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let buffer = chess_browser_core::AnnotatedGame {
            initial_comment: req.initial_comment,
            moves: req.annotations,
        };
        let tags = req.tags.into_tags();
        let pasted = chess_browser_core::parse_pgn_text(&req.pgn).map_err(paste_error)?;
        let outcome = chess_browser_core::apply_paste(chess_browser_core::PasteRequest {
            game_id: req.game_id,
            buffer_annotations: &buffer,
            buffer_tags: &tags,
            buffer_initial_fen: &req.initial_fen,
            pasted,
            mode: chess_browser_core::PasteMode::from_opt(req.mode.as_deref()),
        })
        .map_err(cmd_error)?;
        Ok(match outcome {
            chess_browser_core::PasteOutcome::Applied { data } => {
                PasteOutcomeDto::Applied { data }
            }
            chess_browser_core::PasteOutcome::Conflict {
                ply,
                buffer_san,
                pasted_san,
                can_insert_variation,
            } => PasteOutcomeDto::Conflict {
                ply,
                buffer_san,
                pasted_san,
                can_insert_variation,
            },
        })
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))?
}

/// Serializes the selected games of a database to concatenated PGN text, for
/// copying to the clipboard.
///
/// For a PGN-backed database (`format == "pgn"`) each game's exact file bytes
/// are used, preserving custom tags and original formatting. For a
/// chess-browser database the games are re-serialized from their stored tags,
/// moves and annotations; soft-deleted games are skipped.
#[tauri::command]
async fn copy_games_pgn(
    path: String,
    format: String,
    ids: Vec<u32>,
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<CopyGamesPgnDto, CommandError> {
    let copy_path = path.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let mut parts: Vec<String> = Vec::new();
        if format == "pgn" {
            let db = PgnDatabase::open(Path::new(&copy_path)).map_err(cmd_error)?;
            for &id in &ids {
                if let Some(text) = db.raw_game_text(id) {
                    parts.push(text.trim_end().to_string());
                }
            }
        } else {
            let db = Database::open(Path::new(&copy_path).to_path_buf()).map_err(cmd_error)?;
            for &id in &ids {
                if let Some(text) = db.game_pgn_text(GameId(id)).map_err(cmd_error)? {
                    parts.push(text.trim_end().to_string());
                }
            }
        }
        Ok((parts.join("\n\n"), parts.len()))
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))??;

    let (text, count) = result;
    if count == 0 {
        return Ok(CopyGamesPgnDto {
            bytes: 0,
            count: 0,
            destination: "scratch".to_string(),
        });
    }

    // Prefer the system clipboard, but verify the content actually landed:
    // some Linux compositors report a successful set while leaving the
    // clipboard empty, which a naive arboard write would not detect.
    let verify_text = text.clone();
    let verified_fut = tauri::async_runtime::spawn_blocking(move || {
        system_clipboard_write_verified(&verify_text)
    });
    let verified = match tokio::time::timeout(std::time::Duration::from_secs(3), verified_fut).await
    {
        Ok(Ok(v)) => v,
        _ => false,
    };
    if verified {
        clear_scratch(&state);
        return Ok(CopyGamesPgnDto {
            bytes: text.len(),
            count,
            destination: "system".to_string(),
        });
    }

    // The system clipboard can't be trusted with this content, so keep the
    // games in the app clipboard (a scratch file) instead. The system
    // clipboard is left untouched so the user can still paste its own text.
    let scratch_path = scratch_file_path(&app)?;
    if let Some(parent) = scratch_path.parent() {
        fs::create_dir_all(parent).map_err(|e| {
            CommandError::new("io_error", format!("Failed to create app data dir: {e}"))
        })?;
    }
    fs::write(&scratch_path, &text)
        .map_err(|e| CommandError::new("io_error", format!("Failed to write app clipboard: {e}")))?;
    *state.pgn_clipboard.lock().unwrap() = Some(PgnClipboardSlot {
        path: scratch_path,
    });
    Ok(CopyGamesPgnDto {
        bytes: text.len(),
        count,
        destination: "scratch".to_string(),
    })
}

/// Writes `text` to the system clipboard and reads it back, returning whether
/// the content is still there. Runs on a blocking thread (see the caller).
fn system_clipboard_write_verified(text: &str) -> bool {
    let mut clipboard = match arboard::Clipboard::new() {
        Ok(c) => c,
        Err(_) => return false,
    };
    if clipboard.set_text(text.to_owned()).is_err() {
        return false;
    }
    matches!(clipboard.get_text(), Ok(read_back) if read_back == text)
}

/// The app-clipboard scratch file lives in the app data dir so it survives
/// reboots and is directly usable by the future clipboard database.
fn scratch_file_path(app: &tauri::AppHandle) -> Result<PathBuf, CommandError> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| CommandError::new("io_error", e.to_string()))?;
    Ok(dir.join("clipboard.pgn"))
}

fn clear_scratch(state: &tauri::State<'_, AppState>) {
    if let Some(slot) = state.pgn_clipboard.lock().unwrap().take() {
        let _ = fs::remove_file(&slot.path);
    }
}

/// Reads the app-clipboard scratch text, if any.
fn read_scratch(state: &tauri::State<'_, AppState>) -> Option<String> {
    let slot = state.pgn_clipboard.lock().unwrap().clone()?;
    fs::read_to_string(&slot.path).ok()
}

/// Imports the given PGN text into a database. A chess-browser database
/// applies the same duplicate policy as a file import: games already present
/// are skipped, soft-deleted ones restored, and duplicates within the text
/// skipped. A PGN-backed database appends every game, preserving custom tags.
fn ingest_pgn_blocking(path: &str, format: &str, pgn: &str) -> Result<IngestReportDto, CommandError> {
    if format == "pgn" {
        let mut db = PgnDatabase::open(Path::new(path)).map_err(cmd_error)?;
        let (added, errors) = db.append_pgn_text(pgn).map_err(cmd_error)?;
        Ok(IngestReportDto {
            file: path.to_string(),
            games_added: added,
            games_restored: 0,
            games_skipped: 0,
            errors,
            error: None,
        })
    } else {
        let mut db = Database::open(Path::new(path).to_path_buf()).map_err(cmd_error)?;
        let report = db
            .ingest_pgn_text(pgn, PathBuf::from("Clipboard"))
            .map_err(cmd_error)?;
        Ok(IngestReportDto {
            file: report.file.to_string_lossy().to_string(),
            games_added: report.games_added,
            games_restored: report.games_restored,
            games_skipped: report.games_skipped,
            errors: report.errors,
            error: None,
        })
    }
}

/// Invalidates the games cache and notifies the frontend after an ingest.
fn finalize_ingest(
    state: &tauri::State<'_, AppState>,
    app: &tauri::AppHandle,
    path: &str,
    dto: IngestReportDto,
) -> IngestReportDto {
    state.games_cache.lock().unwrap().remove(path);
    let _ = app.emit("games-changed", GamesChangedDto { path: path.to_string() });
    dto
}

/// Resolves a paste request against the system clipboard text and the app
/// clipboard. Returns "empty" when neither source holds valid games, "pasted"
/// when only one source is valid (or both hold the same games), and
/// "conflict" when both hold valid but different games.
#[tauri::command]
async fn paste_from_clipboard(
    path: String,
    format: String,
    os_text: String,
    state: tauri::State<'_, AppState>,
    app: tauri::AppHandle,
) -> Result<PasteResolveDto, CommandError> {
    let scratch_text = read_scratch(&state);

    let os_hashes = chess_browser_core::pgn_identity_hashes(&os_text).unwrap_or_default();
    let scratch_hashes = match &scratch_text {
        Some(text) => chess_browser_core::pgn_identity_hashes(text).unwrap_or_default(),
        None => Vec::new(),
    };

    let os_valid = !os_hashes.is_empty();
    let scratch_valid = !scratch_hashes.is_empty();

    if !os_valid && !scratch_valid {
        return Ok(PasteResolveDto {
            status: "empty".to_string(),
            report: None,
            sources: None,
        });
    }

    // "Same games" means the same set of game identities, regardless of
    // formatting or order.
    let same = os_valid
        && scratch_valid
        && {
            let mut a = os_hashes.clone();
            a.sort_unstable();
            let mut b = scratch_hashes.clone();
            b.sort_unstable();
            a == b
        };

    if os_valid && (!scratch_valid || same) {
        let pgn = os_text;
        let paste_path = path.clone();
        let result = tauri::async_runtime::spawn_blocking(move || {
            ingest_pgn_blocking(&paste_path, &format, &pgn)
        })
        .await
        .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))??;
        let report = finalize_ingest(&state, &app, &path, result);
        return Ok(PasteResolveDto {
            status: "pasted".to_string(),
            report: Some(report),
            sources: None,
        });
    }

    if scratch_valid && !os_valid {
        let pgn = scratch_text.unwrap();
        let paste_path = path.clone();
        let result = tauri::async_runtime::spawn_blocking(move || {
            ingest_pgn_blocking(&paste_path, &format, &pgn)
        })
        .await
        .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))??;
        let report = finalize_ingest(&state, &app, &path, result);
        return Ok(PasteResolveDto {
            status: "pasted".to_string(),
            report: Some(report),
            sources: None,
        });
    }

    Ok(PasteResolveDto {
        status: "conflict".to_string(),
        report: None,
        sources: Some(PasteSourcesDto {
            system: PasteSourceDto {
                count: os_hashes.len(),
            },
            app: PasteSourceDto {
                count: scratch_hashes.len(),
            },
        }),
    })
}

/// Pastes the games held in the app clipboard (scratch file) into a database.
#[tauri::command]
async fn paste_games_scratch(
    path: String,
    format: String,
    state: tauri::State<'_, AppState>,
    app: tauri::AppHandle,
) -> Result<IngestReportDto, CommandError> {
    let pgn = read_scratch(&state).ok_or_else(|| {
        CommandError::new("clipboard_empty", "The app clipboard is empty")
    })?;
    let paste_path = path.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        ingest_pgn_blocking(&paste_path, &format, &pgn)
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))??;
    Ok(finalize_ingest(&state, &app, &path, result))
}

/// Pastes both the system clipboard text and the app clipboard, concatenated,
/// into a database as a single ingest.
#[tauri::command]
async fn paste_games_both(
    path: String,
    format: String,
    os_text: String,
    state: tauri::State<'_, AppState>,
    app: tauri::AppHandle,
) -> Result<IngestReportDto, CommandError> {
    let mut combined = os_text;
    if let Some(scratch) = read_scratch(&state) {
        if !scratch.trim().is_empty() {
            if !combined.trim().is_empty() {
                combined.push_str("\n\n");
            }
            combined.push_str(&scratch);
        }
    }
    if combined.trim().is_empty() {
        return Err(CommandError::new("invalid_pgn", "Nothing to paste"));
    }
    let paste_path = path.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        ingest_pgn_blocking(&paste_path, &format, &combined)
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))??;
    Ok(finalize_ingest(&state, &app, &path, result))
}

/// Imports the given PGN text (e.g. from the clipboard) into a database.
///
/// A chess-browser database applies the same duplicate policy as a file
/// import: games already present are skipped, soft-deleted ones restored, and
/// duplicates within the pasted text skipped. A PGN-backed database appends
/// every game, preserving custom tags.
#[tauri::command]
async fn paste_games(
    path: String,
    format: String,
    pgn: String,
    state: tauri::State<'_, AppState>,
    app: tauri::AppHandle,
) -> Result<IngestReportDto, CommandError> {
    if pgn.trim().is_empty() {
        return Err(CommandError::new("invalid_pgn", "Clipboard is empty"));
    }
    let paste_path = path.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        ingest_pgn_blocking(&paste_path, &format, &pgn)
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))??;
    Ok(finalize_ingest(&state, &app, &path, result))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreateGameRequest {
    initial_fen: String,
    initial_comment: Option<String>,
    annotations: Vec<chess_browser_core::AnnotatedMove>,
    tags: SaveGameTagsDto,
}

#[derive(Clone, Serialize)]
struct GamesChangedDto {
    path: String,
}

#[tauri::command]
async fn create_game(
    path: String,
    req: CreateGameRequest,
    state: tauri::State<'_, AppState>,
    app: tauri::AppHandle,
) -> Result<u32, CommandError> {
    let save_path = path.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let mut db = Database::open(Path::new(&save_path).to_path_buf()).map_err(cmd_error)?;
        let annotations = chess_browser_core::AnnotatedGame {
            initial_comment: req.initial_comment,
            moves: req.annotations,
        };
        db.create_game(&req.initial_fen, &req.tags.into_tags(), &annotations)
            .map_err(cmd_error)
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))?
    .map(|game_id| {
        state.games_cache.lock().unwrap().remove(&path);
        let _ = app.emit("games-changed", GamesChangedDto { path });
        game_id
    });
    result
}

// ---------------------------------------------------------------------------
// PGN database (browse, open and edit a PGN file in place)
// ---------------------------------------------------------------------------

#[derive(Serialize)]
struct PgnErrorDto {
    section: usize,
    message: String,
}

#[derive(Serialize)]
struct PgnListGamesDto {
    games: Vec<GameRecordDto>,
    errors: Vec<PgnErrorDto>,
}

#[tauri::command]
async fn pgn_list_games(path: String) -> Result<tauri::ipc::Response, CommandError> {
    let open_path = Path::new(&path).to_path_buf();
    let dto: PgnListGamesDto = tauri::async_runtime::spawn_blocking(move || {
        let db = PgnDatabase::open(open_path).map_err(cmd_error)?;
    let games: Vec<GameRecordDto> = db.list_games().into_iter().map(to_dto).collect();
    let errors: Vec<PgnErrorDto> = db
            .errors()
            .iter()
            .map(|(section, message)| PgnErrorDto {
                section: *section,
                message: message.clone(),
            })
            .collect();
        Ok(PgnListGamesDto { games, errors })
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))??;

    let json = serde_json::to_string(&dto)
        .map_err(|e| CommandError::new("serialization_error", format!("Failed to serialize games: {e}")))?;
    Ok(tauri::ipc::Response::new(json))
}

#[tauri::command]
async fn pgn_load_game(path: String, game_id: u32) -> Result<chess_browser_core::GameViewData, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let db = PgnDatabase::open(Path::new(&path).to_path_buf()).map_err(cmd_error)?;
        db.load_game_view(game_id).map_err(cmd_error)
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))?
}

#[tauri::command]
async fn pgn_save_game(path: String, req: SaveGameRequest) -> Result<(), CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut db = PgnDatabase::open(Path::new(&path).to_path_buf()).map_err(cmd_error)?;
        let mut edit = db
            .get_game_edit(req.game_id)
            .ok_or_else(|| CommandError::new("game_not_found", format!("Game {} not found", req.game_id)))?;
        edit.tags = req.tags.into_tags();
        edit.annotations = chess_browser_core::AnnotatedGame {
            initial_comment: req.initial_comment,
            moves: req.annotations,
        };
        db.save_game(req.game_id, &edit).map_err(cmd_error)
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))?
}

#[tauri::command]
async fn pgn_create_game(
    path: String,
    req: CreateGameRequest,
    state: tauri::State<'_, AppState>,
    app: tauri::AppHandle,
) -> Result<u32, CommandError> {
    let save_path = path.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let mut db = PgnDatabase::open(Path::new(&save_path).to_path_buf()).map_err(cmd_error)?;
        let annotations = chess_browser_core::AnnotatedGame {
            initial_comment: req.initial_comment,
            moves: req.annotations,
        };
        db.create_game(&req.initial_fen, &req.tags.into_tags(), &annotations)
            .map_err(cmd_error)
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))?
    .map(|game_id| {
        state.games_cache.lock().unwrap().remove(&path);
        let _ = app.emit("games-changed", GamesChangedDto { path });
        game_id
    });
    result
}

#[tauri::command]
async fn delete_game(
    path: String,
    game_id: u32,
    state: tauri::State<'_, AppState>,
) -> Result<(), CommandError> {
    let delete_path = path.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let db = Database::open(Path::new(&delete_path).to_path_buf()).map_err(cmd_error)?;
        db.delete_game(GameId(game_id)).map_err(cmd_error)
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))?
    .map(|()| {
        state.games_cache.lock().unwrap().remove(&path);
    });
    result
}

#[tauri::command]
async fn purge_deleted_games(
    path: String,
    state: tauri::State<'_, AppState>,
) -> Result<u32, CommandError> {
    let purge_path = path.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let mut db = Database::open(Path::new(&purge_path).to_path_buf()).map_err(cmd_error)?;
        db.purge_deleted().map_err(cmd_error)
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))?
    .map(|count| {
        state.games_cache.lock().unwrap().remove(&path);
        count
    });
    result
}

#[tauri::command]
async fn delete_games(
    path: String,
    ids: Vec<u32>,
    state: tauri::State<'_, AppState>,
) -> Result<u32, CommandError> {
    let delete_path = path.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let db = Database::open(Path::new(&delete_path).to_path_buf()).map_err(cmd_error)?;
        for id in &ids {
            db.delete_game(GameId(*id)).map_err(cmd_error)?;
        }
        Ok(ids.len() as u32)
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))?
    .map(|count| {
        state.games_cache.lock().unwrap().remove(&path);
        count
    });
    result
}

#[tauri::command]
async fn restore_games(
    path: String,
    ids: Vec<u32>,
    state: tauri::State<'_, AppState>,
) -> Result<u32, CommandError> {
    let restore_path = path.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let db = Database::open(Path::new(&restore_path).to_path_buf()).map_err(cmd_error)?;
        for id in &ids {
            db.restore_game(GameId(*id)).map_err(cmd_error)?;
        }
        Ok(ids.len() as u32)
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))?
    .map(|count| {
        state.games_cache.lock().unwrap().remove(&path);
        count
    });
    result
}

#[tauri::command]
async fn pgn_delete_game(path: String, game_id: u32) -> Result<(), CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut db = PgnDatabase::open(Path::new(&path).to_path_buf()).map_err(cmd_error)?;
        db.delete_game(game_id).map_err(cmd_error)
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))?
}

#[tauri::command]
async fn pgn_delete_games(path: String, indices: Vec<u32>) -> Result<u32, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut db = PgnDatabase::open(Path::new(&path).to_path_buf()).map_err(cmd_error)?;
        let mut indices = indices;
        indices.sort_unstable_by(|a, b| b.cmp(a));
        indices.dedup();
        let total = indices.len();
        for index in &indices {
            db.delete_game(*index).map_err(cmd_error)?;
        }
        Ok(total as u32)
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))?
}

// ---------------------------------------------------------------------------
// Clipboard database (system clipboard + scratch PGN file)
// ---------------------------------------------------------------------------

const PANE_SYSTEM: &str = "system";
const PANE_SCRATCH: &str = "scratch";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ClipboardSourceDto {
    status: String,
    games: Vec<GameRecordDto>,
    errors: Vec<PgnErrorDto>,
    error: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ClipboardDbDto {
    system: ClipboardSourceDto,
    scratch: ClipboardSourceDto,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ClipboardWriteBackDto {
    write_back_failed: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ClipboardMoveDto {
    moved: u32,
    write_back_failed: bool,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ClipboardChangedDto {
    pane: String,
}

fn emit_clipboard_changed(app: &tauri::AppHandle, pane: &str) {
    let _ = app.emit("clipboard-changed", ClipboardChangedDto { pane: pane.to_string() });
}

/// Creates the app data dir if needed and returns the scratch file path.
fn ensure_scratch_path(app: &tauri::AppHandle) -> Result<PathBuf, CommandError> {
    let path = scratch_file_path(app)?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| {
            CommandError::new("io_error", format!("Failed to create app data dir: {e}"))
        })?;
    }
    Ok(path)
}

/// The scratch PGN file path as a lossy string, ensuring the app data dir
/// exists (used as the `games-changed` path payload).
fn scratch_path_str(app: &tauri::AppHandle) -> Result<String, CommandError> {
    ensure_scratch_path(app).map(|p| p.to_string_lossy().into_owned())
}

/// Reads the current system clipboard text; a missing/unreadable clipboard
/// reads as empty. Runs on a blocking thread (see the callers).
fn read_os_clipboard_blocking() -> String {
    arboard::Clipboard::new()
        .and_then(|mut c| c.get_text())
        .unwrap_or_default()
}

/// Unique path for a transient PGN snapshot of the system clipboard.
fn system_snapshot_path(app: &tauri::AppHandle) -> Result<PathBuf, CommandError> {
    static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| CommandError::new("io_error", e.to_string()))?;
    let n = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    Ok(dir.join(format!("clipboard-sync-{}-{n}.pgn", std::process::id())))
}

/// Writes `text` into a fresh snapshot file and opens a PGN database on it.
///
/// The snapshot file is the operation's scratch space: `PgnDatabase` persists
/// through it, and the caller reads the resulting text back before removing it.
fn open_system_pane(app: &tauri::AppHandle, text: &str) -> Result<(PgnDatabase, PathBuf), CommandError> {
    let snapshot = system_snapshot_path(app)?;
    if let Some(parent) = snapshot.parent() {
        fs::create_dir_all(parent).map_err(|e| {
            CommandError::new("io_error", format!("Failed to create app data dir: {e}"))
        })?;
    }
    if let Err(e) = fs::write(&snapshot, text) {
        return Err(CommandError::new(
            "io_error",
            format!("Failed to write clipboard snapshot: {e}"),
        ));
    }
    match PgnDatabase::open(&snapshot) {
        Ok(db) => Ok((db, snapshot)),
        Err(e) => {
            let _ = fs::remove_file(&snapshot);
            Err(cmd_error(e))
        }
    }
}

/// Opens the scratch PGN database, creating an empty file when it does not
/// exist yet (an absent scratch file reads as an empty source).
fn open_scratch_pane(app: &tauri::AppHandle) -> Result<PgnDatabase, CommandError> {
    let path = ensure_scratch_path(app)?;
    if !path.exists() {
        fs::write(&path, "").map_err(|e| {
            CommandError::new("io_error", format!("Failed to create app clipboard: {e}"))
        })?;
    }
    PgnDatabase::open(&path).map_err(cmd_error)
}

/// Builds the listing DTO for one clipboard source.
fn build_source(text: &str, db: &PgnDatabase) -> ClipboardSourceDto {
    let games: Vec<GameRecordDto> = db.list_games().into_iter().map(to_dto).collect();
    let errors: Vec<PgnErrorDto> = db
        .errors()
        .iter()
        .map(|(section, message)| PgnErrorDto {
            section: *section,
            message: message.clone(),
        })
        .collect();
    let status = if text.trim().is_empty() {
        "empty".to_string()
    } else if games.is_empty() && errors.is_empty() {
        "no_games".to_string()
    } else if errors.is_empty() {
        "ok".to_string()
    } else {
        "parse_error".to_string()
    };
    ClipboardSourceDto { status, games, errors, error: None }
}

/// Applies a viewer save request to a PGN database.
fn apply_pgn_save(db: &mut PgnDatabase, game_id: u32, req: SaveGameRequest) -> Result<(), CommandError> {
    let mut edit = db
        .get_game_edit(game_id)
        .ok_or_else(|| CommandError::new("game_not_found", format!("Game {} not found", game_id)))?;
    edit.tags = req.tags.into_tags();
    edit.annotations = chess_browser_core::AnnotatedGame {
        initial_comment: req.initial_comment,
        moves: req.annotations,
    };
    db.save_game(game_id, &edit).map_err(cmd_error)
}

/// Appends `text` to the scratch PGN file (creating it if needed) and points
/// the app-clipboard slot at it, so the legacy paste flows see the content.
fn append_to_scratch(
    state: &tauri::State<'_, AppState>,
    app: &tauri::AppHandle,
    text: &str,
) -> Result<(), CommandError> {
    if text.trim().is_empty() {
        return Ok(());
    }
    let path = ensure_scratch_path(app)?;
    let mut existing = String::new();
    if path.exists() {
        existing = std::fs::read_to_string(&path)
            .map_err(|e| CommandError::new("io_error", format!("Failed to read app clipboard: {e}")))?;
    }
    let joined = if existing.trim().is_empty() {
        text.to_string()
    } else {
        format!("{existing}\n\n{text}")
    };
    fs::write(&path, joined)
        .map_err(|e| CommandError::new("io_error", format!("Failed to write app clipboard: {e}")))?;
    *state.pgn_clipboard.lock().unwrap() = Some(PgnClipboardSlot { path });
    Ok(())
}

/// Writes `text` back to the system clipboard, verifying it landed. When the
/// write fails (too large for the compositor, dropped content, etc.) the
/// attempted payload is appended to the scratch file so nothing is lost, and
/// `true` is returned. An empty payload clears the clipboard by design.
async fn system_write_back(
    state: &tauri::State<'_, AppState>,
    app: &tauri::AppHandle,
    text: &str,
) -> Result<bool, CommandError> {
    if text.trim().is_empty() {
        let _ = system_clipboard_write_verified("");
        return Ok(false);
    }
    let verify_text = text.to_string();
    let verified_fut = tauri::async_runtime::spawn_blocking(move || {
        system_clipboard_write_verified(&verify_text)
    });
    let verified = match tokio::time::timeout(std::time::Duration::from_secs(3), verified_fut).await {
        Ok(Ok(v)) => v,
        _ => false,
    };
    if verified {
        return Ok(false);
    }
    append_to_scratch(state, app, text)?;
    Ok(true)
}

/// Lists the games of both clipboards (system clipboard text and scratch file).
#[tauri::command]
async fn clipboard_list(app: tauri::AppHandle) -> Result<tauri::ipc::Response, CommandError> {
    let scratch_path = ensure_scratch_path(&app)?;
    let dto: ClipboardDbDto = tauri::async_runtime::spawn_blocking(move || {
        let system_text = read_os_clipboard_blocking();
        let (system_db, sys_snapshot) = open_system_pane(&app, &system_text)?;
        let system = build_source(&system_text, &system_db);
        drop(system_db);
        let _ = fs::remove_file(&sys_snapshot);

        let scratch = if scratch_path.exists() {
            match PgnDatabase::open(&scratch_path) {
                Ok(db) => {
                    let text = std::fs::read_to_string(&scratch_path).unwrap_or_default();
                    build_source(&text, &db)
                }
                Err(e) => ClipboardSourceDto {
                    status: "parse_error".into(),
                    games: Vec::new(),
                    errors: Vec::new(),
                    error: Some(e.to_string()),
                },
            }
        } else {
            ClipboardSourceDto {
                status: "empty".into(),
                games: Vec::new(),
                errors: Vec::new(),
                error: None,
            }
        };

        Ok(ClipboardDbDto { system, scratch })
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))??;

    let json = serde_json::to_string(&dto)
        .map_err(|e| CommandError::new("serialization_error", format!("Failed to serialize games: {e}")))?;
    Ok(tauri::ipc::Response::new(json))
}

/// Loads one game of a clipboard pane into the viewer.
#[tauri::command]
async fn clipboard_load_game(
    pane: String,
    game_id: u32,
    app: tauri::AppHandle,
) -> Result<chess_browser_core::GameViewData, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        if pane == PANE_SCRATCH {
            let db = open_scratch_pane(&app)?;
            return db.load_game_view(game_id).map_err(cmd_error);
        }
        let text = read_os_clipboard_blocking();
        let (db, snapshot) = open_system_pane(&app, &text)?;
        let result = db.load_game_view(game_id).map_err(cmd_error);
        let _ = fs::remove_file(&snapshot);
        result
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))?
}

/// Saves an edited game back into a clipboard pane, in place.
///
/// Editing the system clipboard rewrites the whole text; when that write-back
/// is rejected (too large/empty failure) the attempted payload is preserved in
/// the scratch file and `writeBackFailed` is reported so the UI can tell the
/// user nothing was lost.
#[tauri::command]
async fn clipboard_save_game(
    pane: String,
    game_id: u32,
    req: SaveGameRequest,
    state: tauri::State<'_, AppState>,
    app: tauri::AppHandle,
) -> Result<ClipboardWriteBackDto, CommandError> {
    if pane == PANE_SCRATCH {
        tauri::async_runtime::spawn_blocking({
            let app = app.clone();
            move || {
                let mut db = open_scratch_pane(&app)?;
                apply_pgn_save(&mut db, game_id, req)
            }
        })
        .await
        .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))??;
        *state.pgn_clipboard.lock().unwrap() = Some(PgnClipboardSlot { path: ensure_scratch_path(&app)? });
        emit_clipboard_changed(&app, PANE_SCRATCH);
        let _ = app.emit("games-changed", GamesChangedDto { path: scratch_path_str(&app)? });
        return Ok(ClipboardWriteBackDto { write_back_failed: false });
    }

    let new_text = tauri::async_runtime::spawn_blocking({
        let app = app.clone();
        move || {
            let text = read_os_clipboard_blocking();
            let (mut db, snapshot) = open_system_pane(&app, &text)?;
            let result = apply_pgn_save(&mut db, game_id, req).and_then(|()| {
                std::fs::read_to_string(&snapshot).map_err(|e| {
                    CommandError::new("io_error", format!("Failed to read clipboard snapshot: {e}"))
                })
            });
            let _ = fs::remove_file(&snapshot);
            result
        }
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))??;

    let write_back_failed = system_write_back(&state, &app, &new_text).await?;
    emit_clipboard_changed(&app, PANE_SYSTEM);
    Ok(ClipboardWriteBackDto { write_back_failed })
}

/// Creates a brand-new game in a clipboard pane.
#[tauri::command]
async fn clipboard_create_game(
    pane: String,
    req: CreateGameRequest,
    state: tauri::State<'_, AppState>,
    app: tauri::AppHandle,
) -> Result<u32, CommandError> {
    if pane == PANE_SCRATCH {
        let result = tauri::async_runtime::spawn_blocking({
            let app = app.clone();
            move || {
                let mut db = open_scratch_pane(&app)?;
                let annotations = chess_browser_core::AnnotatedGame {
                    initial_comment: req.initial_comment,
                    moves: req.annotations,
                };
                db.create_game(&req.initial_fen, &req.tags.into_tags(), &annotations)
                    .map_err(cmd_error)
            }
        })
        .await
        .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))??;
        *state.pgn_clipboard.lock().unwrap() = Some(PgnClipboardSlot { path: ensure_scratch_path(&app)? });
        emit_clipboard_changed(&app, PANE_SCRATCH);
        let _ = app.emit("games-changed", GamesChangedDto { path: scratch_path_str(&app)? });
        return Ok(result);
    }

    let (id, new_text) = tauri::async_runtime::spawn_blocking({
        let app = app.clone();
        move || {
            let text = read_os_clipboard_blocking();
            let (mut db, snapshot) = open_system_pane(&app, &text)?;
            let annotations = chess_browser_core::AnnotatedGame {
                initial_comment: req.initial_comment,
                moves: req.annotations,
            };
            let id = db.create_game(&req.initial_fen, &req.tags.into_tags(), &annotations).map_err(cmd_error)?;
            let new_text = std::fs::read_to_string(&snapshot).map_err(|e| {
                CommandError::new("io_error", format!("Failed to read clipboard snapshot: {e}"))
            })?;
            let _ = fs::remove_file(&snapshot);
            Ok::<(u32, String), CommandError>((id, new_text))
        }
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))??;

    let _ = system_write_back(&state, &app, &new_text).await?;
    emit_clipboard_changed(&app, PANE_SYSTEM);
    Ok(id)
}

/// Removes games from a clipboard pane. On the system clipboard the rewritten
/// text is verified; on a failed write-back the remainder is preserved in the
/// scratch file.
#[tauri::command]
async fn clipboard_delete_games(
    pane: String,
    ids: Vec<u32>,
    state: tauri::State<'_, AppState>,
    app: tauri::AppHandle,
) -> Result<u32, CommandError> {
    let total = ids.len() as u32;
    if pane == PANE_SCRATCH {
        let count = tauri::async_runtime::spawn_blocking({
            let app = app.clone();
            move || {
                let mut db = open_scratch_pane(&app)?;
                let mut desc = ids.clone();
                desc.sort_unstable_by(|a, b| b.cmp(a));
                desc.dedup();
                let total = desc.len();
                for id in &desc {
                    if db.get_game(*id).is_some() {
                        db.delete_game(*id).map_err(cmd_error)?;
                    }
                }
                Ok(total as u32)
            }
        })
        .await
        .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))??;
        *state.pgn_clipboard.lock().unwrap() = Some(PgnClipboardSlot { path: ensure_scratch_path(&app)? });
        emit_clipboard_changed(&app, PANE_SCRATCH);
        let _ = app.emit("games-changed", GamesChangedDto { path: scratch_path_str(&app)? });
        return Ok(count);
    }

    let new_text = tauri::async_runtime::spawn_blocking({
        let app = app.clone();
        move || {
            let text = read_os_clipboard_blocking();
            let (mut db, snapshot) = open_system_pane(&app, &text)?;
            let mut desc = ids.clone();
            desc.sort_unstable_by(|a, b| b.cmp(a));
            desc.dedup();
            for id in &desc {
                if db.get_game(*id).is_some() {
                    db.delete_game(*id).map_err(cmd_error)?;
                }
            }
            let new_text = std::fs::read_to_string(&snapshot).map_err(|e| {
                CommandError::new("io_error", format!("Failed to read clipboard snapshot: {e}"))
            })?;
            let _ = fs::remove_file(&snapshot);
            Ok::<String, CommandError>(new_text)
        }
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))??;

    let _ = system_write_back(&state, &app, &new_text).await?;
    emit_clipboard_changed(&app, PANE_SYSTEM);
    Ok(total)
}

/// Moves the selected games of one clipboard pane to the other.
///
/// system -> scratch: the games are appended to the scratch file, then the
/// remaining text is written back to the system clipboard (on failure it is
/// also preserved in scratch). scratch -> system: the games are appended to
/// the current system clipboard text and only removed from the scratch file
/// once the write-back is verified, so a failed move loses nothing.
#[tauri::command]
async fn clipboard_move(
    source_pane: String,
    ids: Vec<u32>,
    state: tauri::State<'_, AppState>,
    app: tauri::AppHandle,
) -> Result<ClipboardMoveDto, CommandError> {
    let moved = ids.len() as u32;
    if moved == 0 {
        return Ok(ClipboardMoveDto { moved: 0, write_back_failed: false });
    }

    if source_pane == PANE_SYSTEM {
        let (captured, new_text) = tauri::async_runtime::spawn_blocking({
            let app = app.clone();
            move || {
                let text = read_os_clipboard_blocking();
                let (mut db, snapshot) = open_system_pane(&app, &text)?;
                let mut captured: Vec<String> = Vec::new();
                for &id in &ids {
                    if let Some(raw) = db.raw_game_text(id) {
                        captured.push(raw.trim_end().to_string());
                    }
                }
                let mut desc = ids.clone();
                desc.sort_unstable_by(|a, b| b.cmp(a));
                desc.dedup();
                for id in &desc {
                    if db.get_game(*id).is_some() {
                        db.delete_game(*id).map_err(cmd_error)?;
                    }
                }
                let new_text = std::fs::read_to_string(&snapshot).map_err(|e| {
                    CommandError::new("io_error", format!("Failed to read clipboard snapshot: {e}"))
                })?;
                let _ = fs::remove_file(&snapshot);
                Ok::<(String, String), CommandError>((captured.join("\n\n"), new_text))
            }
        })
        .await
        .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))??;

        append_to_scratch(&state, &app, &captured)?;
        let write_back_failed = system_write_back(&state, &app, &new_text).await?;
        emit_clipboard_changed(&app, PANE_SYSTEM);
        let _ = app.emit("games-changed", GamesChangedDto { path: scratch_path_str(&app)? });
        return Ok(ClipboardMoveDto { moved, write_back_failed });
    }

    // source == scratch
    let (captured, ids) = tauri::async_runtime::spawn_blocking({
        let app = app.clone();
        move || {
            let db = open_scratch_pane(&app)?;
            let mut captured: Vec<String> = Vec::new();
            for &id in &ids {
                if let Some(raw) = db.raw_game_text(id) {
                    captured.push(raw.trim_end().to_string());
                }
            }
            Ok::<(String, Vec<u32>), CommandError>((captured.join("\n\n"), ids))
        }
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))??;

    let new_text = tauri::async_runtime::spawn_blocking(move || {
        let current = read_os_clipboard_blocking();
        let joined = if current.trim().is_empty() {
            captured.clone()
        } else {
            format!("{current}\n\n{captured}")
        };
        Ok::<String, CommandError>(joined)
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))??;

    let write_back_failed = system_write_back(&state, &app, &new_text).await?;
    if !write_back_failed {
        tauri::async_runtime::spawn_blocking({
            let app = app.clone();
            move || {
                let mut db = open_scratch_pane(&app)?;
                let mut desc = ids;
                desc.sort_unstable_by(|a, b| b.cmp(a));
                desc.dedup();
                for id in &desc {
                    if db.get_game(*id).is_some() {
                        db.delete_game(*id).map_err(cmd_error)?;
                    }
                }
                Ok::<(), CommandError>(())
            }
        })
        .await
        .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))??;
        *state.pgn_clipboard.lock().unwrap() = Some(PgnClipboardSlot { path: ensure_scratch_path(&app)? });
    }
    emit_clipboard_changed(&app, PANE_SCRATCH);
    let _ = app.emit("games-changed", GamesChangedDto { path: scratch_path_str(&app)? });
    Ok(ClipboardMoveDto { moved, write_back_failed })
}

/// Serializes the current viewer buffer (including unsaved edits) of a
/// clipboard game to PGN, including the source's custom tags.
#[tauri::command]
async fn clipboard_copy_game(
    pane: String,
    game_id: u32,
    req: CopyGameRequest,
    app: tauri::AppHandle,
) -> Result<String, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let raw_tags: Vec<(String, String)> = if pane == PANE_SCRATCH {
            open_scratch_pane(&app)?
                .get_game_edit(game_id)
                .map(|edit| edit.raw_tags)
                .unwrap_or_default()
        } else {
            let text = read_os_clipboard_blocking();
            let (db, snapshot) = open_system_pane(&app, &text)?;
            let raw_tags = db.get_game_edit(game_id).map(|edit| edit.raw_tags).unwrap_or_default();
            let _ = fs::remove_file(&snapshot);
            raw_tags
        };
        let tags = req.tags.into_tags();
        let initial_comment = req.initial_comment.clone();
        let annotations = chess_browser_core::AnnotatedGame {
            initial_comment: initial_comment.clone(),
            moves: req.annotations,
        };
        chess_browser_core::serialize_buffer_to_pgn(
            &raw_tags,
            &tags,
            &req.initial_fen,
            initial_comment.as_deref(),
            &annotations,
        )
        .map_err(cmd_error)
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))?
}

#[tauri::command]
async fn append_games_to_scratchpad(
    path: String,
    format: String,
    ids: Vec<u32>,
    state: tauri::State<'_, AppState>,
    app: tauri::AppHandle,
) -> Result<usize, CommandError> {
    let append_path = path.clone();
    let parts = tauri::async_runtime::spawn_blocking(move || {
        let mut parts: Vec<String> = Vec::new();
        if format == "pgn" {
            let db = PgnDatabase::open(Path::new(&append_path)).map_err(cmd_error)?;
            for &id in &ids {
                if let Some(text) = db.raw_game_text(id) {
                    parts.push(text.trim_end().to_string());
                }
            }
        } else {
            let db = Database::open(Path::new(&append_path).to_path_buf()).map_err(cmd_error)?;
            for &id in &ids {
                if let Some(text) = db.game_pgn_text(GameId(id)).map_err(cmd_error)? {
                    parts.push(text.trim_end().to_string());
                }
            }
        }
        Ok::<Vec<String>, CommandError>(parts)
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))??;

    if parts.is_empty() {
        return Ok(0);
    }

    let text = parts.join("\n\n");
    append_to_scratch(&state, &app, &text)?;
    emit_clipboard_changed(&app, PANE_SCRATCH);
    let _ = app.emit("games-changed", GamesChangedDto { path: scratch_path_str(&app)? });
    Ok(parts.len())
}

#[tauri::command]
async fn clear_scratchpad(
    state: tauri::State<'_, AppState>,
    app: tauri::AppHandle,
) -> Result<(), CommandError> {
    let path = ensure_scratch_path(&app)?;
    fs::write(&path, "")
        .map_err(|e| CommandError::new("io_error", format!("Failed to clear app scratch: {e}")))?;
    *state.pgn_clipboard.lock().unwrap() = Some(PgnClipboardSlot { path });
    emit_clipboard_changed(&app, PANE_SCRATCH);
    let _ = app.emit("games-changed", GamesChangedDto { path: scratch_path_str(&app)? });
    Ok(())
}

#[tauri::command]
fn validate_move(fen: String, uci: String) -> Result<MoveResultDto, String> {
    let mut board = BoardState::new(Some(&fen)).map_err(|e| e.to_string())?;
    let result = board.try_move(&uci).map_err(|e| e.to_string())?;
    Ok(MoveResultDto {
        fen: result.fen,
        turn_color: match result.turn_color {
            chess_browser_core::Color::White => "white".to_string(),
            chess_browser_core::Color::Black => "black".to_string(),
        },
        is_check: result.is_check,
        legal_moves: result.legal_moves,
        san: result.san,
    })
}

// ---------------------------------------------------------------------------
// Board state sharing (for filter dialog board tab)
// ---------------------------------------------------------------------------

#[tauri::command]
fn set_board_state(
    label: String,
    title: String,
    fen: String,
    state: tauri::State<'_, AppState>,
    app: tauri::AppHandle,
) {
    state.board_states.lock().unwrap().insert(label, BoardStateEntry { title, fen });
    let _ = app.emit("board-states-changed", ());
}

#[tauri::command]
fn remove_board_state(label: String, state: tauri::State<'_, AppState>, app: tauri::AppHandle) {
    state.board_states.lock().unwrap().remove(&label);
    let _ = app.emit("board-states-changed", ());
}

#[derive(Serialize)]
struct BoardStateInfo {
    label: String,
    title: String,
    fen: String,
}

#[tauri::command]
fn list_board_states(state: tauri::State<'_, AppState>) -> Vec<BoardStateInfo> {
    state.board_states.lock().unwrap()
        .iter()
        .map(|(label, entry)| BoardStateInfo {
            label: label.clone(),
            title: entry.title.clone(),
            fen: entry.fen.clone(),
        })
        .collect()
}

#[tauri::command]
fn get_config() -> Config {
    load_config()
}

#[tauri::command]
fn save_config(config: Config) -> Result<(), String> {
    write_config_file(&config)
}

fn run_import(
    db_path: String,
    pgn_paths: Vec<String>,
    mut on_file_done: impl FnMut(usize, usize, bool, &IngestReportDto) -> Result<(), String>,
) -> Result<Vec<IngestReportDto>, String> {
    use chess_browser_core::Database;
    let path = Path::new(&db_path).to_path_buf();
    let mut db = Database::open(path).map_err(|e| format!("Failed to open database: {}", e))?;
    let total = pgn_paths.len();
    let mut reports = Vec::new();
    for (index, pgn_path) in pgn_paths.iter().enumerate() {
        on_file_done(
            index,
            total,
            false,
            &IngestReportDto {
                file: pgn_path.clone(),
                games_added: 0,
                games_restored: 0,
                games_skipped: 0,
                errors: Vec::new(),
                error: None,
            },
        )?;
        let dto = match db.ingest_pgn(Path::new(pgn_path)) {
            Ok(report) => IngestReportDto {
                file: report.file.to_string_lossy().to_string(),
                games_added: report.games_added,
                games_restored: report.games_restored,
                games_skipped: report.games_skipped,
                errors: report.errors,
                error: None,
            },
            Err(e) => IngestReportDto {
                file: pgn_path.clone(),
                games_added: 0,
                games_restored: 0,
                games_skipped: 0,
                errors: Vec::new(),
                error: Some(format!("Failed to import {}: {}", pgn_path, e)),
            },
        };
        on_file_done(index, total, true, &dto)?;
        reports.push(dto);
    }
    Ok(reports)
}

#[tauri::command]
async fn import_pgns(
    db_path: String,
    pgn_paths: Vec<String>,
    state: tauri::State<'_, AppState>,
) -> Result<Vec<IngestReportDto>, String> {
    let import_path = db_path.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        run_import(import_path, pgn_paths, |_, _, _, _| Ok(()))
    })
    .await
    .map_err(|e| format!("Import task panicked: {}", e))
    .and_then(|r| r);
    state.games_cache.lock().unwrap().remove(&db_path);
    result
}

#[tauri::command]
async fn import_pgns_with_progress(
    db_path: String,
    pgn_paths: Vec<String>,
    on_progress: tauri::ipc::Channel<ImportProgressDto>,
    state: tauri::State<'_, AppState>,
) -> Result<Vec<IngestReportDto>, String> {
    let import_path = db_path.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        run_import(import_path, pgn_paths, |index, total, done, dto| {
            on_progress
                .send(ImportProgressDto {
                    index,
                    total,
                    file: dto.file.clone(),
                    games_added: dto.games_added,
                    games_restored: dto.games_restored,
                    games_skipped: dto.games_skipped,
                    errors: dto.errors.clone(),
                    error: dto.error.clone(),
                    done,
                })
                .map_err(|e| format!("Failed to send progress: {}", e))
        })
    })
    .await
    .map_err(|e| format!("Import task panicked: {}", e))
    .and_then(|r| r);
    state.games_cache.lock().unwrap().remove(&db_path);
    result
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct FilePropertiesDto {
    name: String,
    path: String,
    entry_type: String,
    size_bytes: u64,
    created_at: Option<u64>,
    game_count: u64,
    imported_files: Vec<ImportedFileDto>,
    indexes: Vec<IndexDto>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ImportedFileDto {
    name: String,
    path: String,
    exists: bool,
    size_bytes: Option<u64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct IndexDto {
    name: String,
    size_bytes: u64,
}

#[tauri::command]
async fn get_file_properties(path: String) -> Result<FilePropertiesDto, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let path_buf = Path::new(&path).to_path_buf();
        let name = path_buf
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| path.clone());

        let meta = std::fs::metadata(&path_buf)
            .map_err(|e| format!("Failed to read metadata: {}", e))?;
        let size_bytes = meta.len();
        let created_at = meta
            .created()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .or_else(|| {
                meta.modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_secs())
            });

        let is_database = path_buf.is_dir()
            && path_buf.join("games.idx").exists()
            && path_buf.join("games.dat").exists();

        if is_database {
            let props = chess_browser_core::Database::inspect(&path_buf).map_err(|e| e.to_string())?;
            let imported_files = props
                .imported_files
                .into_iter()
                .map(|f| ImportedFileDto {
                    name: f
                        .path
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_default(),
                    path: f.path.to_string_lossy().to_string(),
                    exists: f.exists,
                    size_bytes: f.size_bytes,
                })
                .collect();
            let indexes = props
                .indexes
                .into_iter()
                .map(|i| IndexDto { name: i.name, size_bytes: i.size_bytes })
                .collect();
            return Ok(FilePropertiesDto {
                name,
                path,
                entry_type: "database".to_string(),
                size_bytes,
                created_at,
                game_count: props.game_count,
                imported_files,
                indexes,
            });
        }

        if path_buf.is_file() && name.to_lowercase().ends_with(".pgn") {
            let game_count =
                chess_browser_core::count_games(&path_buf).map_err(|e| e.to_string())?;
            return Ok(FilePropertiesDto {
                name,
                path,
                entry_type: "pgn_file".to_string(),
                size_bytes,
                created_at,
                game_count,
                imported_files: Vec::new(),
                indexes: Vec::new(),
            });
        }

        Err("Path is not a PGN file or chess browser database".to_string())
    })
    .await
    .map_err(|e| format!("Task panicked: {e}"))?
}

#[tauri::command]
fn resolve_favorites(paths: Vec<String>) -> Vec<FsEntry> {
    let mut entries = Vec::new();
    for path_str in paths {
        let path = Path::new(&path_str);
        let name = match path.file_name() {
            Some(n) => n.to_string_lossy().to_string(),
            None => continue,
        };
        if path.is_dir() && path.join("games.idx").exists() && path.join("games.dat").exists() {
            entries.push(FsEntry {
                name,
                path: path_str,
                entry_type: FsEntryType::Database,
            });
        } else if path_str.ends_with(".pgn") && path.is_file() {
            entries.push(FsEntry {
                name,
                path: path_str,
                entry_type: FsEntryType::PgnFile,
            });
        }
    }
    entries
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::Destroyed = event {
                let label = window.label();
                if label.starts_with("game-") {
                    let app = window.app_handle();
                    app.state::<AppState>().board_states.lock().unwrap().remove(label);
                    let _ = app.emit("board-states-changed", ());
                }
            }
        })
        .manage(AppState {
            board_states: Mutex::new(HashMap::new()),
            games_cache: Mutex::new(HashMap::new()),
            pgn_clipboard: Mutex::new(None),
        })
        .invoke_handler(tauri::generate_handler![
            list_directory,
            get_default_directory,
            open_database,
            create_database,
            create_folder,
            list_games,
            filter_games,
            list_players,
            list_events,
            load_game,
            save_game,
            new_game_view,
            copy_game_pgn,
            apply_paste_game,
            copy_games_pgn,
            paste_from_clipboard,
            paste_games_scratch,
            paste_games_both,
            paste_games,
            create_game,
            delete_game,
            delete_games,
            restore_games,
            purge_deleted_games,
            pgn_list_games,
            pgn_load_game,
            pgn_save_game,
            pgn_create_game,
            pgn_delete_game,
            pgn_delete_games,
            clipboard_list,
            clipboard_load_game,
            clipboard_save_game,
            clipboard_create_game,
            clipboard_delete_games,
            clipboard_move,
            clipboard_copy_game,
            append_games_to_scratchpad,
            clear_scratchpad,
            validate_move,
            set_board_state,
            remove_board_state,
            list_board_states,
            get_config,
            save_config,
            resolve_favorites,
            import_pgns,
            import_pgns_with_progress,
            get_file_properties,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_dto_accepts_partial_filters() {
        let by_event: FilterDto =
            serde_json::from_str(r#"{"event":"Alpha"}"#).expect("partial event filter");
        assert_eq!(by_event.ignore_colors, false);
        assert_eq!(by_event.event.as_deref(), Some("Alpha"));
        assert!(by_event.player.is_none());

        let by_player: FilterDto =
            serde_json::from_str(r#"{"player":"Alice"}"#).expect("partial player filter");
        assert_eq!(by_player.ignore_colors, false);
        assert_eq!(by_player.player.as_deref(), Some("Alice"));

        let with_flag: FilterDto =
            serde_json::from_str(r#"{"player":"Alice","ignoreColors":true}"#).unwrap();
        assert_eq!(with_flag.ignore_colors, true);
    }

    #[test]
    fn paste_outcome_dto_serde_shape() {
        let conflict = PasteOutcomeDto::Conflict {
            ply: 1,
            buffer_san: "e5".into(),
            pasted_san: "c5".into(),
            can_insert_variation: true,
        };
        let json = serde_json::to_value(conflict).unwrap();
        assert_eq!(json["kind"], "conflict");
        assert_eq!(json["ply"], 1);
        assert_eq!(json["buffer_san"], "e5");
        assert_eq!(json["pasted_san"], "c5");
        assert_eq!(json["can_insert_variation"], true);
    }

    #[test]
    fn ingest_report_dto_serde_shape() {
        let dto = IngestReportDto {
            file: "Clipboard".into(),
            games_added: 3,
            games_restored: 1,
            games_skipped: 2,
            errors: vec![(2, "bad move".into())],
            error: None,
        };
        let json = serde_json::to_value(dto).unwrap();
        assert_eq!(json["file"], "Clipboard");
        assert_eq!(json["gamesAdded"], 3);
        assert_eq!(json["gamesRestored"], 1);
        assert_eq!(json["gamesSkipped"], 2);
        assert_eq!(json["errors"][0][0], 2);
        assert_eq!(json["errors"][0][1], "bad move");
    }

    #[test]
    fn copy_games_pgn_dto_serde_shape() {
        let dto = CopyGamesPgnDto {
            bytes: 4096,
            count: 190,
            destination: "system".into(),
        };
        let json = serde_json::to_value(dto).unwrap();
        assert_eq!(json["bytes"], 4096);
        assert_eq!(json["count"], 190);
        assert_eq!(json["destination"], "system");
    }

    #[test]
    fn paste_resolve_dto_serde_shape() {
        let empty = PasteResolveDto {
            status: "empty".into(),
            report: None,
            sources: None,
        };
        let json = serde_json::to_value(empty).unwrap();
        assert_eq!(json["status"], "empty");
        assert!(json["report"].is_null());
        assert!(json["sources"].is_null());

        let conflict = PasteResolveDto {
            status: "conflict".into(),
            report: None,
            sources: Some(PasteSourcesDto {
                system: PasteSourceDto { count: 190 },
                app: PasteSourceDto { count: 5 },
            }),
        };
        let json = serde_json::to_value(conflict).unwrap();
        assert_eq!(json["status"], "conflict");
        assert_eq!(json["sources"]["system"]["count"], 190);
        assert_eq!(json["sources"]["app"]["count"], 5);
    }
}
