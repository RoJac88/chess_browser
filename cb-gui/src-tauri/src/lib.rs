use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::Mutex;

use chess_browser_core::{BoardState, Database, GameDate, GameId, GameResult, ListedGame};

struct AppState {
    board_states: Mutex<HashMap<String, BoardStateEntry>>,
}

#[derive(Serialize, Deserialize, Clone)]
struct BoardStateEntry {
    title: String,
    fen: String,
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
fn open_database(path: String) -> Result<(), String> {
    println!("Opening database: {}", path);
    Ok(())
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
    }
}

#[tauri::command]
fn list_games(path: String) -> Result<Vec<GameRecordDto>, String> {
    let db = Database::open(Path::new(&path).to_path_buf()).map_err(|e| e.to_string())?;
    let games = db.list_games().map_err(|e| e.to_string())?;
    Ok(games.into_iter().map(to_dto).collect())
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
fn load_game(path: String, game_id: u32) -> Result<chess_browser_core::GameViewData, String> {
    let db = Database::open(Path::new(&path).to_path_buf()).map_err(|e| e.to_string())?;
    chess_browser_core::load_game_view(&db, GameId(game_id)).map_err(|e| e.to_string())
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
fn set_board_state(label: String, title: String, fen: String, state: tauri::State<'_, AppState>) {
    state.board_states.lock().unwrap().insert(label, BoardStateEntry { title, fen });
}

#[tauri::command]
fn remove_board_state(label: String, state: tauri::State<'_, AppState>) {
    state.board_states.lock().unwrap().remove(&label);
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

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .manage(AppState {
            board_states: Mutex::new(HashMap::new()),
        })
        .invoke_handler(tauri::generate_handler![
            list_directory,
            get_default_directory,
            open_database,
            list_games,
            load_game,
            validate_move,
            set_board_state,
            remove_board_state,
            list_board_states,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
