use std::path::Path;

use chess_browser_core::{CbdbGameId, Database};

use crate::dto::{
    filter_to_metadata_query, to_dto, FilterDto, GameIdsPageDto, GameRecordDto, GameSelectorDto,
    GamesPageDto, GamesQueryDto, SelectionStatsDto,
};
use crate::error::{cmd_error, CommandError};

/// Resolves an all-matching selector into the candidate set used for paging:
/// `None` when there is no board filter (plain metadata SQL), otherwise the
/// deduped position-match ids intersected with the metadata filter.
fn selector_candidates(
    db: &mut Database,
    filter: Option<&FilterDto>,
) -> Result<Option<Vec<CbdbGameId>>, CommandError> {
    match filter.and_then(crate::dto::filter_to_board_filter) {
        None => Ok(None),
        Some(board) => {
            let metadata = filter.map(filter_to_metadata_query).unwrap_or_default();
            let ids = db
                .position_candidate_ids(&board, &metadata)
                .map_err(cmd_error)?;
            Ok(Some(ids))
        }
    }
}

#[tauri::command]
pub async fn query_games(
    state: tauri::State<'_, crate::AppState>,
    path: String,
    query: GamesQueryDto,
) -> Result<tauri::ipc::Response, CommandError> {
    let open_path = Path::new(&path).to_path_buf();
    // Cap concurrent page queries so no client behavior can flood SQLite.
    let _permit = state
        .page_permits
        .acquire()
        .await
        .map_err(|e| CommandError::new("task_failed", format!("Semaphore closed: {e}")))?;
    let dto: GamesPageDto = tauri::async_runtime::spawn_blocking(move || {
        let mut db = Database::open_existing(open_path).map_err(cmd_error)?;
        let metadata = filter_to_metadata_query(&query.filter);
        let candidates = selector_candidates(&mut db, Some(&query.filter))?;
        let limit = query.limit.min(500);
        let (total, games) = match candidates.as_deref() {
            None => db
                .list_games_page(
                    &metadata,
                    &query.sort_column,
                    query.descending,
                    query.offset,
                    limit,
                    query.include_total,
                )
                .map_err(cmd_error)?,
            Some(candidates) => db
                .list_games_page_candidates(
                    &metadata,
                    candidates,
                    &query.sort_column,
                    query.descending,
                    query.offset,
                    limit,
                    query.include_total,
                )
                .map_err(cmd_error)?,
        };
        Ok(GamesPageDto {
            total,
            offset: query.offset,
            games: games
                .into_iter()
                .map(to_dto)
                .collect::<Vec<GameRecordDto>>(),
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
pub async fn query_game_ids(
    state: tauri::State<'_, crate::AppState>,
    path: String,
    filter: Option<FilterDto>,
    sort_column: Option<String>,
    descending: Option<bool>,
    offset: u64,
    limit: u32,
) -> Result<tauri::ipc::Response, CommandError> {
    let open_path = Path::new(&path).to_path_buf();
    let _permit = state
        .page_permits
        .acquire()
        .await
        .map_err(|e| CommandError::new("task_failed", format!("Semaphore closed: {e}")))?;
    let dto: GameIdsPageDto = tauri::async_runtime::spawn_blocking(move || {
        let mut db = Database::open_existing(open_path).map_err(cmd_error)?;
        let metadata = filter
            .as_ref()
            .map(filter_to_metadata_query)
            .unwrap_or_default();
        let sort_column = sort_column.unwrap_or_else(|| "date".to_string());
        let descending = descending.unwrap_or(false);
        let candidates = selector_candidates(&mut db, filter.as_ref())?;
        let limit = limit.min(10_000);
        let (total, ids) = db
            .page_game_ids(
                &metadata,
                candidates.as_deref(),
                &sort_column,
                descending,
                offset,
                limit,
            )
            .map_err(cmd_error)?;
        Ok(GameIdsPageDto {
            total,
            offset,
            ids: ids.into_iter().map(|id| id.0).collect(),
        })
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))??;

    let json = serde_json::to_string(&dto).map_err(|e| {
        CommandError::new(
            "serialization_error",
            format!("Failed to serialize ids: {e}"),
        )
    })?;
    Ok(tauri::ipc::Response::new(json))
}

/// Counts for a selection without materializing it: total size plus how many
/// rows are deletable/restorable. All-matching selections are resolved with
/// SQL COUNTs so multi-million-game selections stay cheap.
#[tauri::command]
pub async fn selection_stats(
    path: String,
    selector: GameSelectorDto,
) -> Result<SelectionStatsDto, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut db = Database::open_existing(Path::new(&path).to_path_buf()).map_err(cmd_error)?;
        compute_selection_stats(&mut db, &selector)
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))?
}

pub(crate) fn compute_selection_stats(
    db: &mut Database,
    selector: &GameSelectorDto,
) -> Result<SelectionStatsDto, CommandError> {
    match selector {
        GameSelectorDto::Ids { .. } => {
            let ids = selector.resolve_ids(db).map_err(cmd_error)?;
            if ids.is_empty() {
                return Ok(SelectionStatsDto {
                    total: 0,
                    deletable: 0,
                    restorable: 0,
                });
            }
            // Chunked COUNTs keep this bounded even for large manual spans.
            let total = db.count_game_ids(&ids, None).map_err(cmd_error)?;
            let deletable = db.count_game_ids(&ids, Some(false)).map_err(cmd_error)?;
            let restorable = total - deletable;
            Ok(SelectionStatsDto {
                total,
                deletable,
                restorable,
            })
        }
        GameSelectorDto::AllMatching {
            filter,
            exclude_ids,
        } => {
            let metadata = filter
                .as_ref()
                .map(filter_to_metadata_query)
                .unwrap_or_default();
            let excluded: Vec<CbdbGameId> = exclude_ids.iter().copied().map(CbdbGameId).collect();
            match filter.as_ref().and_then(crate::dto::filter_to_board_filter) {
                None => {
                    let total = db
                        .count_matching_games(&metadata, None, &excluded)
                        .map_err(cmd_error)?;
                    let deletable = db
                        .count_matching_games(&metadata, Some(false), &excluded)
                        .map_err(cmd_error)?;
                    let restorable = total - deletable;
                    Ok(SelectionStatsDto {
                        total,
                        deletable,
                        restorable,
                    })
                }
                Some(board) => {
                    // Candidates are already filtered by the metadata query.
                    let mut ids = db
                        .position_candidate_ids(&board, &metadata)
                        .map_err(cmd_error)?;
                    if !excluded.is_empty() {
                        use std::collections::HashSet;
                        let set: HashSet<u32> = excluded.iter().map(|id| id.0).collect();
                        ids.retain(|id| !set.contains(&id.0));
                    }
                    let total = ids.len() as u64;
                    if total == 0 {
                        return Ok(SelectionStatsDto {
                            total: 0,
                            deletable: 0,
                            restorable: 0,
                        });
                    }
                    let active = db
                        .count_candidate_games(&ids, Some(false))
                        .map_err(cmd_error)?;
                    Ok(SelectionStatsDto {
                        total,
                        deletable: active,
                        restorable: total - active,
                    })
                }
            }
        }
    }
}

/// Applies delete/restore for any selection shape. All-matching selectors are
/// resolved inside SQLite wherever possible.
pub(crate) fn apply_selection_deleted(
    db: &mut Database,
    selector: &GameSelectorDto,
    deleted: bool,
) -> Result<u32, CommandError> {
    match selector {
        GameSelectorDto::Ids { .. } => {
            let ids = selector.resolve_ids(db).map_err(cmd_error)?;
            if deleted {
                db.delete_games(&ids).map_err(cmd_error)
            } else {
                db.restore_games(&ids).map_err(cmd_error)
            }
        }
        GameSelectorDto::AllMatching {
            filter,
            exclude_ids,
        } => {
            let metadata = filter
                .as_ref()
                .map(filter_to_metadata_query)
                .unwrap_or_default();
            let excluded: Vec<CbdbGameId> = exclude_ids.iter().copied().map(CbdbGameId).collect();
            match filter.as_ref().and_then(crate::dto::filter_to_board_filter) {
                None => db
                    .mark_matching_excluding(&metadata, deleted, &excluded)
                    .map_err(cmd_error),
                Some(board) => {
                    let mut ids = db
                        .position_candidate_ids(&board, &metadata)
                        .map_err(cmd_error)?;
                    if !excluded.is_empty() {
                        use std::collections::HashSet;
                        let set: HashSet<u32> = excluded.iter().map(|id| id.0).collect();
                        ids.retain(|id| !set.contains(&id.0));
                    }
                    if deleted {
                        db.delete_games(&ids).map_err(cmd_error)
                    } else {
                        db.restore_games(&ids).map_err(cmd_error)
                    }
                }
            }
        }
    }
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
