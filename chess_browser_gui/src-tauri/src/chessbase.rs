//! Read-only ChessBase (classic CBH) browse commands.
//! Moves + metadata only, dispatched via `ChessbaseDb`.

use std::path::Path;

use chess_browser_core::{CbhQueryable, ChessbaseDb, is_chessbase_path};

use crate::dto::{GamesPageDto, to_dto};
use crate::error::{cmd_error, CommandError, task_panicked};

#[tauri::command]
pub async fn cbh_query_games(
    state: tauri::State<'_, crate::AppState>,
    path: String,
    query: crate::dto::GamesQueryDto,
) -> Result<tauri::ipc::Response, CommandError> {
    if !is_chessbase_path(Path::new(&path)) {
        return Err(CommandError::new("error", format!("Not a ChessBase database: {path}")));
    }
    // Acquire page permit like CBDB to bound backend concurrency
    let _permit = state
        .page_permits
        .acquire()
        .await
        .map_err(|e| CommandError::new("task_failed", format!("Semaphore closed: {e}")))?;
    let sessions = state.chessbase_sessions.clone();
    let dto: GamesPageDto = tauri::async_runtime::spawn_blocking(move || -> Result<GamesPageDto, CommandError> {
        let crate::dto::GamesQueryDto {
            filter,
            limit,
            offset,
            sort_column,
            descending,
            include_total,
        } = query;
        let metadata = crate::dto::filter_to_metadata_query(&filter);
        let params = chess_browser_core::ListParams {
            sort: &sort_column,
            descending,
            offset,
            limit: limit.min(500),
            include_total,
        };
        let (total, games) = sessions
            .with(&path, |db| Ok(CbhQueryable::cbh_page_games(db, &metadata, params)))
            .map_err(cmd_error)?;
        Ok(GamesPageDto {
            total,
            offset,
            games: games.into_iter().map(to_dto).collect(),
        })
    })
    .await
    .map_err(task_panicked)??;

    let json = serde_json::to_string(&dto).map_err(|e| CommandError::new("serialization_error", format!("{e}")))?;
    Ok(tauri::ipc::Response::new(json))
}

#[tauri::command]
pub async fn cbh_load_game(
    state: tauri::State<'_, crate::AppState>,
    path: String,
    game_id: u32,
) -> Result<chess_browser_core::GameViewData, CommandError> {
    let sessions = state.chessbase_sessions.clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<chess_browser_core::GameViewData, CommandError> {
        sessions
            .with(&path, |db| match db {
                ChessbaseDb::Classic(classic) => {
                    let idx = game_id as usize;
                    let tags = classic.tags_for(idx).ok_or(chess_browser_core::ChessBrowserError::Other(format!("Game {game_id} not found")))?;
                    let decoded = classic.decoded_moves(idx)?;
                    let initial_fen = decoded.initial_fen.unwrap_or_else(|| "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1".to_string());
                    Ok(chess_browser_core::build_game_view(game_id, initial_fen, &decoded.moves, None, &tags, None)?)
                }
            })
            .map_err(cmd_error)
    })
    .await
    .map_err(task_panicked)?
}

#[tauri::command]
pub async fn cbh_list_players(
    state: tauri::State<'_, crate::AppState>,
    path: String,
) -> Result<tauri::ipc::Response, CommandError> {
    let sessions = state.chessbase_sessions.clone();
    let entries = tauri::async_runtime::spawn_blocking(move || -> Result<Vec<chess_browser_core::PlayerEntry>, CommandError> {
        sessions
            .with(&path, |db| Ok(CbhQueryable::cbh_list_players(db)))
            .map_err(cmd_error)
    })
    .await
    .map_err(task_panicked)??;
    let json = serde_json::to_string(&entries).map_err(|e| CommandError::new("serialization_error", format!("{e}")))?;
    Ok(tauri::ipc::Response::new(json))
}

#[tauri::command]
pub async fn cbh_list_events(
    state: tauri::State<'_, crate::AppState>,
    path: String,
) -> Result<tauri::ipc::Response, CommandError> {
    let sessions = state.chessbase_sessions.clone();
    let entries = tauri::async_runtime::spawn_blocking(move || -> Result<Vec<chess_browser_core::EventEntry>, CommandError> {
        sessions
            .with(&path, |db| Ok(CbhQueryable::cbh_list_events(db)))
            .map_err(cmd_error)
    })
    .await
    .map_err(task_panicked)??;
    let json = serde_json::to_string(&entries).map_err(|e| CommandError::new("serialization_error", format!("{e}")))?;
    Ok(tauri::ipc::Response::new(json))
}
