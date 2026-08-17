use std::path::Path;

use chess_browser_core::PgnDatabase;
use tauri::Emitter;

use crate::dto::{pgn_to_dto, GameRecordDto, PgnErrorDto, PgnListGamesDto};
use crate::error::{cmd_error, CommandError};

#[tauri::command]
pub async fn pgn_list_games(path: String) -> Result<tauri::ipc::Response, CommandError> {
    let open_path = Path::new(&path).to_path_buf();
    let dto: PgnListGamesDto = tauri::async_runtime::spawn_blocking(move || {
        let db = PgnDatabase::open_existing(open_path).map_err(cmd_error)?;
        let games: Vec<GameRecordDto> = db.list_games().into_iter().map(pgn_to_dto).collect();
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

    let json = serde_json::to_string(&dto).map_err(|e| {
        CommandError::new(
            "serialization_error",
            format!("Failed to serialize games: {e}"),
        )
    })?;
    Ok(tauri::ipc::Response::new(json))
}

#[tauri::command]
pub async fn pgn_load_game(
    path: String,
    game_id: u32,
) -> Result<chess_browser_core::GameViewData, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let db = PgnDatabase::open_existing(Path::new(&path).to_path_buf()).map_err(cmd_error)?;
        db.load_game_view(game_id).map_err(cmd_error)
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))?
}

#[tauri::command]
pub async fn pgn_save_game(
    path: String,
    req: crate::dto::SaveGameRequest,
) -> Result<(), CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut db =
            PgnDatabase::open_existing(Path::new(&path).to_path_buf()).map_err(cmd_error)?;
        let mut edit = db.get_game_edit(req.game_id).ok_or_else(|| {
            CommandError::new("game_not_found", format!("Game {} not found", req.game_id))
        })?;
        edit.tags = req.tags.into_tags();
        edit.annotations = chess_browser_core::AnnotatedGame {
            initial_comment: req.initial_comment,
            initial_tags: req.initial_tags,
            moves: req.annotations,
        };
        db.save_game(req.game_id, &edit).map_err(cmd_error)
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))?
}

#[tauri::command]
pub async fn pgn_create_game(
    path: String,
    req: crate::dto::CreateGameRequest,
    state: tauri::State<'_, crate::AppState>,
    app: tauri::AppHandle,
) -> Result<u32, CommandError> {
    let save_path = path.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let mut db =
            PgnDatabase::open_existing(Path::new(&save_path).to_path_buf()).map_err(cmd_error)?;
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
        let _ = app.emit("games-changed", crate::dto::GamesChangedDto { path });
        game_id
    });
    result
}

#[tauri::command]
pub async fn pgn_delete_game(path: String, game_id: u32) -> Result<(), CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut db =
            PgnDatabase::open_existing(Path::new(&path).to_path_buf()).map_err(cmd_error)?;
        db.delete_game(game_id).map_err(cmd_error)
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))?
}

#[tauri::command]
pub async fn pgn_delete_games(path: String, indices: Vec<u32>) -> Result<u32, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut db =
            PgnDatabase::open_existing(Path::new(&path).to_path_buf()).map_err(cmd_error)?;
        db.delete_games(&indices).map_err(cmd_error)
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))?
}

/// Applies a viewer save request to a PGN database.
pub fn apply_pgn_save(
    db: &mut PgnDatabase,
    game_id: u32,
    req: crate::dto::SaveGameRequest,
) -> Result<(), CommandError> {
    let mut edit = db.get_game_edit(game_id).ok_or_else(|| {
        CommandError::new("game_not_found", format!("Game {} not found", game_id))
    })?;
    edit.tags = req.tags.into_tags();
    edit.annotations = chess_browser_core::AnnotatedGame {
        initial_comment: req.initial_comment,
        initial_tags: req.initial_tags,
        moves: req.annotations,
    };
    db.save_game(game_id, &edit).map_err(cmd_error)
}
