use chess_browser_core::{ChessBrowserError, ListParams, PgnDatabase};
use tauri::Emitter;

use crate::dto::{pgn_to_dto, GamesPageDto, GamesQueryDto, PgnErrorDto};
use crate::error::{cmd_error, CommandError};

#[tauri::command]
pub async fn pgn_query_games(
    state: tauri::State<'_, crate::AppState>,
    path: String,
    query: GamesQueryDto,
) -> Result<tauri::ipc::Response, CommandError> {
    let sessions = state.pgn_sessions.clone();
    let dto = tauri::async_runtime::spawn_blocking(move || {
        let GamesQueryDto {
            filter,
            limit,
            offset,
            sort_column,
            descending,
            include_total,
        } = query;
        // Board (position) filters have no PGN counterpart — there is no
        // position index over a raw file — so only the metadata part of the
        // filter applies.
        let metadata = crate::dto::filter_to_metadata_query(&filter);
        let page = sessions
            .with(&path, |db| {
                Ok(db.page_games(
                    &metadata,
                    &ListParams {
                        sort: &sort_column,
                        descending,
                        offset,
                        limit,
                        include_total,
                    },
                ))
            })
            .map_err(cmd_error)?;
        Ok(GamesPageDto {
            total: u64::from(page.total),
            offset,
            games: page.games.into_iter().map(pgn_to_dto).collect(),
        })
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
pub async fn pgn_parse_errors(
    state: tauri::State<'_, crate::AppState>,
    path: String,
) -> Result<tauri::ipc::Response, CommandError> {
    let sessions = state.pgn_sessions.clone();
    let dto = tauri::async_runtime::spawn_blocking(move || {
        let raw_errors = sessions
            .with(&path, |db| Ok(db.errors().to_vec()))
            .map_err(cmd_error)?;
        let dto: Vec<PgnErrorDto> = raw_errors
            .iter()
            .map(|(section, message)| PgnErrorDto {
                section: *section,
                message: message.clone(),
            })
            .collect();
        Ok(dto)
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))??;

    let json = serde_json::to_string(&dto).map_err(|e| {
        CommandError::new(
            "serialization_error",
            format!("Failed to serialize parse errors: {e}"),
        )
    })?;
    Ok(tauri::ipc::Response::new(json))
}

#[tauri::command]
pub async fn pgn_load_game(
    state: tauri::State<'_, crate::AppState>,
    path: String,
    game_id: u32,
) -> Result<chess_browser_core::GameViewData, CommandError> {
    let sessions = state.pgn_sessions.clone();
    tauri::async_runtime::spawn_blocking(move || {
        sessions
            .with(&path, |db| db.load_game_view(game_id))
            .map_err(cmd_error)
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))?
}

#[tauri::command]
pub async fn pgn_save_game(
    state: tauri::State<'_, crate::AppState>,
    path: String,
    req: crate::dto::SaveGameRequest,
) -> Result<(), CommandError> {
    let sessions = state.pgn_sessions.clone();
    let touched = path.clone();
    tauri::async_runtime::spawn_blocking(move || {
        sessions
            .with(&path, |db| apply_pgn_save(db, req.game_id, req))
            .map_err(cmd_error)
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))??;
    // The shared entity cache cannot detect PGN file writes by mtime (there
    // is no metadata.db), so player/event lists are dropped explicitly.
    state
        .entity_cache
        .drop_paths(std::slice::from_ref(&touched));
    Ok(())
}

#[tauri::command]
pub async fn pgn_create_game(
    state: tauri::State<'_, crate::AppState>,
    path: String,
    req: crate::dto::CreateGameRequest,
    app: tauri::AppHandle,
) -> Result<u32, CommandError> {
    let sessions = state.pgn_sessions.clone();
    let emit_path = path.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        sessions
            .with(&path, |db| {
                let annotations = chess_browser_core::AnnotatedGame {
                    initial_comment: req.initial_comment,
                    initial_tags: req.initial_tags,
                    moves: req.annotations,
                };
                db.create_game(&req.initial_fen, &req.tags.into_tags(), &annotations)
            })
            .map_err(cmd_error)
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))?
    .inspect(|_game_id| {
        // Tag edits can change player/event aggregations (see pgn_save_game).
        state
            .entity_cache
            .drop_paths(std::slice::from_ref(&emit_path));
        let _ = app.emit(
            "games-changed",
            crate::dto::GamesChangedDto { path: emit_path },
        );
    });
    result
}

#[tauri::command]
pub async fn pgn_delete_game(
    state: tauri::State<'_, crate::AppState>,
    path: String,
    game_id: u32,
) -> Result<(), CommandError> {
    let sessions = state.pgn_sessions.clone();
    let touched = path.clone();
    tauri::async_runtime::spawn_blocking(move || {
        sessions
            .with(&path, |db| db.delete_game(game_id).map(|_| ()))
            .map_err(cmd_error)
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))??;
    state
        .entity_cache
        .drop_paths(std::slice::from_ref(&touched));
    Ok(())
}

#[tauri::command]
pub async fn pgn_delete_games(
    state: tauri::State<'_, crate::AppState>,
    path: String,
    indices: Vec<u32>,
) -> Result<u32, CommandError> {
    let sessions = state.pgn_sessions.clone();
    let touched = path.clone();
    let count = tauri::async_runtime::spawn_blocking(move || {
        sessions
            .with(&path, |db| db.delete_games(&indices))
            .map_err(cmd_error)
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))??;
    state
        .entity_cache
        .drop_paths(std::slice::from_ref(&touched));
    Ok(count)
}

/// True when `path` points at a raw PGN file rather than a CBDB directory.
pub fn is_pgn_path(path: &str) -> bool {
    path.to_ascii_lowercase().ends_with(".pgn")
}

/// Resolves a game selector against a PGN file's in-memory catalog.
/// Position filters have no PGN counterpart and are rejected.
pub fn resolve_pgn_selector(
    db: &PgnDatabase,
    selector: &crate::dto::GameSelectorDto,
) -> chess_browser_core::Result<Vec<u32>> {
    let (filter, exclude_ids) = match selector {
        crate::dto::GameSelectorDto::Ids { ids } => return Ok(ids.clone()),
        crate::dto::GameSelectorDto::AllMatching {
            filter,
            exclude_ids,
        } => (filter, exclude_ids),
    };
    if filter
        .as_deref()
        .and_then(crate::dto::filter_to_board_filter)
        .is_some()
    {
        return Err(ChessBrowserError::Other(
            "Position filters are not supported for PGN files".into(),
        ));
    }
    let metadata = filter
        .as_deref()
        .map(crate::dto::filter_to_metadata_query)
        .unwrap_or_default();
    let page = db.page_games(
        &metadata,
        &ListParams {
            sort: "id",
            descending: false,
            offset: 0,
            limit: u32::MAX,
            include_total: false,
        },
    );
    if exclude_ids.is_empty() {
        Ok(page.games.into_iter().map(|g| g.id.0).collect())
    } else {
        use std::collections::HashSet;
        let excluded: HashSet<u32> = exclude_ids.iter().copied().collect();
        Ok(page
            .games
            .into_iter()
            .map(|g| g.id.0)
            .filter(|id| !excluded.contains(id))
            .collect())
    }
}

/// Resolves an all-matching (or explicit ids) selection into PGN ordinals,
/// so bulk operations can act on a filtered set without materializing it in
/// any window.
#[tauri::command]
pub async fn pgn_matching_ids(
    state: tauri::State<'_, crate::AppState>,
    path: String,
    selector: crate::dto::GameSelectorDto,
) -> Result<Vec<u32>, CommandError> {
    let sessions = state.pgn_sessions.clone();
    tauri::async_runtime::spawn_blocking(move || {
        sessions
            .with(&path, |db| crate::pgn::resolve_pgn_selector(db, &selector))
            .map_err(cmd_error)
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))?
}

/// Applies a viewer save request to a PGN database. Runs inside a session's
/// exclusive lock, so the read-edit-write sequence is atomic with respect to
/// other commands on the same file.
pub fn apply_pgn_save(
    db: &mut PgnDatabase,
    game_id: u32,
    req: crate::dto::SaveGameRequest,
) -> chess_browser_core::Result<()> {
    let mut edit = db
        .get_game_edit(game_id)
        .ok_or_else(|| ChessBrowserError::Other(format!("Game {game_id} not found")))?;
    edit.tags = req.tags.into_tags();
    edit.annotations = chess_browser_core::AnnotatedGame {
        initial_comment: req.initial_comment,
        initial_tags: req.initial_tags,
        moves: req.annotations,
    };
    db.save_game(game_id, &edit)
}
