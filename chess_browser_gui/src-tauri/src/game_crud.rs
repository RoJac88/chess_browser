use std::path::Path;

use tauri_specta::Event;
use chess_browser_core::{CbdbGameId, Database};
use crate::dto::GamesChangedDto;
use crate::error::{cmd_error, CommandError, task_panicked};

#[tauri::command]
#[specta::specta]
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
    .map_err(task_panicked)?
    .inspect(|_game_id| {
        state.bump_generation();
        let _ = crate::events::GamesChanged(GamesChangedDto { path }).emit(&app);
    });
    result
}

#[tauri::command]
#[specta::specta]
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
    .map_err(task_panicked)?
    .map(|()| {
        state.bump_generation();
        let _ = crate::events::GamesChanged(GamesChangedDto { path }).emit(&app);
    });
    result
}
