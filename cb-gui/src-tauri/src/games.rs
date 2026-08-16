use std::path::Path;

use chess_browser_core::Database;

use crate::dto::{
    filter_to_board_filter, filter_to_metadata_query, to_dto, FilterDto, GameRecordDto,
};
use crate::error::{cmd_error, CommandError};

#[tauri::command]
pub async fn list_games(
    path: String,
    state: tauri::State<'_, crate::AppState>,
) -> Result<tauri::ipc::Response, CommandError> {
    if let Some(cached) = state.games_cache.lock().unwrap().get(&path) {
        return Ok(tauri::ipc::Response::new(cached.clone()));
    }

    let open_path = Path::new(&path).to_path_buf();
    let games: Vec<GameRecordDto> = tauri::async_runtime::spawn_blocking(move || {
        let db = Database::open_existing(open_path).map_err(cmd_error)?;
        let games = db.list_games().map_err(cmd_error)?;
        Ok(games.into_iter().map(to_dto).collect())
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))??;

    let json = serde_json::to_string(&games).map_err(|e| {
        CommandError::new(
            "serialization_error",
            format!("Failed to serialize games: {e}"),
        )
    })?;
    state.games_cache.lock().unwrap().insert(path, json.clone());
    Ok(tauri::ipc::Response::new(json))
}

#[tauri::command]
pub async fn filter_games(
    path: String,
    filter: FilterDto,
) -> Result<Vec<GameRecordDto>, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut db = Database::open_existing(Path::new(&path).to_path_buf()).map_err(cmd_error)?;
        let query = filter_to_metadata_query(&filter);
        let board = filter_to_board_filter(&filter);
        let games = db.filter_games(&query, board.as_ref()).map_err(cmd_error)?;
        Ok(games.into_iter().map(to_dto).collect())
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))?
}

#[tauri::command]
pub async fn list_players(
    path: String,
) -> Result<Vec<chess_browser_core::PlayerEntry>, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let db = Database::open_existing(Path::new(&path).to_path_buf()).map_err(cmd_error)?;
        db.list_players().map_err(cmd_error)
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))?
}

#[tauri::command]
pub async fn list_events(
    path: String,
) -> Result<Vec<chess_browser_core::EventEntry>, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let db = Database::open_existing(Path::new(&path).to_path_buf()).map_err(cmd_error)?;
        db.list_events().map_err(cmd_error)
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))?
}
