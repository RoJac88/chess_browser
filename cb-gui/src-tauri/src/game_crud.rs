use std::path::Path;

use chess_browser_core::{CbdbGameId, Database};
use tauri::Emitter;

use crate::dto::GamesChangedDto;
use crate::error::{cmd_error, CommandError};

#[tauri::command]
pub async fn create_game(
    path: String,
    req: crate::dto::CreateGameRequest,
    state: tauri::State<'_, crate::AppState>,
    app: tauri::AppHandle,
) -> Result<u32, CommandError> {
    let save_path = path.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let mut db =
            Database::open_existing(Path::new(&save_path).to_path_buf()).map_err(cmd_error)?;
        let annotations = chess_browser_core::AnnotatedGame {
            initial_comment: req.initial_comment,
            initial_tags: req.initial_tags,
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
pub async fn delete_game(
    path: String,
    game_id: u32,
    state: tauri::State<'_, crate::AppState>,
    app: tauri::AppHandle,
) -> Result<(), CommandError> {
    let delete_path = path.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let db =
            Database::open_existing(Path::new(&delete_path).to_path_buf()).map_err(cmd_error)?;
        db.delete_game(CbdbGameId(game_id)).map_err(cmd_error)
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))?
    .map(|()| {
        state.games_cache.lock().unwrap().remove(&path);
        let _ = app.emit("games-changed", GamesChangedDto { path });
    });
    result
}

#[tauri::command]
pub async fn delete_games(
    path: String,
    ids: Vec<u32>,
    state: tauri::State<'_, crate::AppState>,
    app: tauri::AppHandle,
) -> Result<u32, CommandError> {
    let delete_path = path.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let db =
            Database::open_existing(Path::new(&delete_path).to_path_buf()).map_err(cmd_error)?;
        db.delete_games(&ids.iter().copied().map(CbdbGameId).collect::<Vec<_>>())
            .map_err(cmd_error)
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))?
    .map(|count| {
        state.games_cache.lock().unwrap().remove(&path);
        let _ = app.emit("games-changed", GamesChangedDto { path });
        count
    });
    result
}

#[tauri::command]
pub async fn restore_games(
    path: String,
    ids: Vec<u32>,
    state: tauri::State<'_, crate::AppState>,
    app: tauri::AppHandle,
) -> Result<u32, CommandError> {
    let restore_path = path.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let db =
            Database::open_existing(Path::new(&restore_path).to_path_buf()).map_err(cmd_error)?;
        db.restore_games(&ids.iter().copied().map(CbdbGameId).collect::<Vec<_>>())
            .map_err(cmd_error)
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))?
    .map(|count| {
        state.games_cache.lock().unwrap().remove(&path);
        let _ = app.emit("games-changed", GamesChangedDto { path });
        count
    });
    result
}

#[tauri::command]
pub async fn purge_deleted_games(
    path: String,
    state: tauri::State<'_, crate::AppState>,
    app: tauri::AppHandle,
) -> Result<u32, CommandError> {
    let purge_path = path.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let mut db =
            Database::open_existing(Path::new(&purge_path).to_path_buf()).map_err(cmd_error)?;
        db.purge_deleted().map_err(cmd_error)
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))?
    .map(|count| {
        state.games_cache.lock().unwrap().remove(&path);
        let _ = app.emit("games-changed", GamesChangedDto { path });
        count
    });
    result
}
