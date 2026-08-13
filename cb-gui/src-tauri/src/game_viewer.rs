use std::path::Path;

use chess_browser_core::{BoardState, Database, GameId};

use crate::dto::MoveResultDto;
use crate::error::{CommandError, cmd_error};

#[tauri::command]
pub async fn load_game(path: String, game_id: u32) -> Result<chess_browser_core::GameViewData, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let db = Database::open_existing(Path::new(&path).to_path_buf()).map_err(|e| e.to_string())?;
        chess_browser_core::load_game_view(&db, GameId(game_id)).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("Task panicked: {e}"))?
}

#[tauri::command]
pub async fn save_game(
    path: String,
    req: crate::dto::SaveGameRequest,
    state: tauri::State<'_, crate::AppState>,
) -> Result<(), CommandError> {
    let save_path = path.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let mut db = Database::open_existing(Path::new(&save_path).to_path_buf()).map_err(cmd_error)?;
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

#[tauri::command]
pub fn new_game_view() -> Result<chess_browser_core::GameViewData, CommandError> {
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

#[tauri::command]
pub fn tree_to_annotations(
    initial_comment: Option<String>,
    tree: chess_browser_core::GameTreeNode,
) -> chess_browser_core::AnnotatedGame {
    chess_browser_core::annotated_game_from_tree(initial_comment, &tree)
}

#[tauri::command]
pub fn validate_move(fen: String, uci: String) -> Result<MoveResultDto, String> {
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
