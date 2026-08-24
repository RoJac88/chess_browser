use std::path::Path;

use chess_browser_core::{CbdbGameId, Database};
use tauri::{Emitter, Manager};

use crate::dto::GamesChangedDto;
use crate::error::{cmd_error, CommandError};

#[tauri::command]
pub async fn create_game(
    state: tauri::State<'_, crate::AppState>,
    path: String,
    req: crate::dto::CreateGameRequest,
    app: tauri::AppHandle,
) -> Result<u32, CommandError> {
    let save_path = path.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let mut db =
            Database::open_writer(Path::new(&save_path).to_path_buf()).map_err(cmd_error)?;
        let annotations = chess_browser_core::AnnotatedGame {
            initial_comment: req.initial_comment,
            initial_tags: req.initial_tags,
            moves: req.annotations,
        };
        let custom_tags = req.tags.custom_tags.clone();
        db.create_game(
            &req.initial_fen,
            &req.tags.into_tags(),
            custom_tags.as_slice(),
            &annotations,
        )
        .map_err(cmd_error)
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))?
    .map(|game_id| {
        state.bump_generation();
        let _ = app.emit("games-changed", GamesChangedDto { path });
        game_id
    });
    result
}

#[tauri::command]
pub async fn delete_game(
    state: tauri::State<'_, crate::AppState>,
    path: String,
    game_id: u32,
    app: tauri::AppHandle,
) -> Result<(), CommandError> {
    let delete_path = path.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let db = Database::open_writer(Path::new(&delete_path).to_path_buf()).map_err(cmd_error)?;
        db.delete_game(CbdbGameId(game_id)).map_err(cmd_error)
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))?
    .map(|()| {
        state.bump_generation();
        let _ = app.emit("games-changed", GamesChangedDto { path });
    });
    result
}

#[tauri::command]
pub async fn delete_games(
    state: tauri::State<'_, crate::AppState>,
    path: String,
    selector: crate::dto::GameSelectorDto,
    app: tauri::AppHandle,
) -> Result<u32, CommandError> {
    let delete_path = path.clone();
    let delete_app = app.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let state_guard = delete_app.state::<crate::AppState>();
        let mut db =
            Database::open_writer(Path::new(&delete_path).to_path_buf()).map_err(cmd_error)?;
        crate::games::attach_rebuild_hooks(&mut db, &delete_app, &state_guard, &delete_path);
        let outcome = crate::games::apply_selection_deleted(&mut db, &selector, true);
        crate::games::detach_rebuild_hooks(&state_guard, &delete_app, &delete_path);
        outcome
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))?
    .map(|count| {
        state.bump_generation();
        let _ = app.emit("games-changed", GamesChangedDto { path });
        count
    });
    result
}

#[tauri::command]
pub async fn restore_games(
    state: tauri::State<'_, crate::AppState>,
    path: String,
    selector: crate::dto::GameSelectorDto,
    app: tauri::AppHandle,
) -> Result<u32, CommandError> {
    let restore_path = path.clone();
    let restore_app = app.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let state_guard = restore_app.state::<crate::AppState>();
        let mut db =
            Database::open_writer(Path::new(&restore_path).to_path_buf()).map_err(cmd_error)?;
        crate::games::attach_rebuild_hooks(&mut db, &restore_app, &state_guard, &restore_path);
        let outcome = crate::games::apply_selection_deleted(&mut db, &selector, false);
        crate::games::detach_rebuild_hooks(&state_guard, &restore_app, &restore_path);
        outcome
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))?
    .map(|count| {
        state.bump_generation();
        let _ = app.emit("games-changed", GamesChangedDto { path });
        count
    });
    result
}

#[tauri::command]
pub async fn purge_deleted_games(
    state: tauri::State<'_, crate::AppState>,
    path: String,
    app: tauri::AppHandle,
) -> Result<u32, CommandError> {
    let purge_path = path.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let mut db =
            Database::open_writer(Path::new(&purge_path).to_path_buf()).map_err(cmd_error)?;
        db.purge_deleted().map_err(cmd_error)
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))?
    .map(|count| {
        state.bump_generation();
        let _ = app.emit("games-changed", GamesChangedDto { path });
        count
    });
    result
}
