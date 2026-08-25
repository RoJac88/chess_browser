use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use chess_browser_core::{CbdbGameId, Database};
use tauri::{Emitter, Manager};

use crate::dto::{
    filter_to_metadata_query, to_dto, DbCacheInfoDto, FilterDto, GameIdsPageDto, GameRecordDto,
    GameSelectorDto, GamesPageDto, GamesQueryDto, SelectionStatsDto,
};
use crate::error::{cmd_error, CommandError};
use crate::{AppState, CandidateCacheEntry};

/// Installs a shared cancel flag plus a progress observer on `db`, registering
/// the flag under the database path so [`cancel_index_rebuild`] can find it.
/// Progress flows to the frontend as throttled `index-rebuild-progress`
/// events while a lazy index rebuild replays the database.
pub(crate) fn attach_rebuild_hooks(
    db: &mut Database,
    app: &tauri::AppHandle,
    state: &AppState,
    path: &str,
) {
    let cancel = Arc::new(AtomicBool::new(false));
    if let Ok(mut registry) = state.rebuild_cancels.lock() {
        registry.insert(path.to_string(), Arc::clone(&cancel));
    }
    db.set_rebuild_cancel(cancel);

    let emitter = app.clone();
    let event_path = path.to_string();
    db.set_rebuild_observer(Some(Box::new(move |progress| {
        emitter
            .emit(
                "index-rebuild-progress",
                serde_json::json!({
                    "path": event_path,
                    "gamesDone": progress.games_done,
                    "gamesTotal": progress.games_total,
                }),
            )
            .map_err(|e| {
                chess_browser_core::ChessBrowserError::Other(format!(
                    "could not emit rebuild progress: {e}"
                ))
            })?;
        Ok(())
    })));
}

/// Removes the cancel registration and tells the frontend the rebuild phase
/// for this database is over. Safe to call even when no rebuild happened.
pub(crate) fn detach_rebuild_hooks(state: &AppState, app: &tauri::AppHandle, path: &str) {
    if let Ok(mut registry) = state.rebuild_cancels.lock() {
        registry.remove(path);
    }
    let _ = app.emit(
        "index-rebuild-finished",
        serde_json::json!({ "path": path }),
    );
}

/// Builds the candidate-cache fingerprint for a filter: only board-filtered
/// queries are expensive enough to cache. The key folds in the resolved board
/// filter and metadata query so any filter change misses naturally.
fn candidate_cache_key(path: &str, filter: &FilterDto) -> Option<String> {
    let board = crate::dto::filter_to_board_filter(filter)?;
    let metadata = filter_to_metadata_query(filter);
    Some(format!("{path}\u{1f}{board:?}\u{1f}{metadata:?}"))
}

/// Resolves an all-matching selector into the candidate set used for paging:
/// `None` when there is no board filter (plain metadata SQL), otherwise the
/// deduped position-match ids intersected with the metadata filter. Results
/// are memoized per (database path, filter fingerprint, data generation), so
/// paging a huge selection pays one scan instead of one scan per page.
fn selector_candidates(
    db: &mut Database,
    state: &AppState,
    path: &str,
    filter: Option<&FilterDto>,
) -> Result<Option<Arc<Vec<CbdbGameId>>>, CommandError> {
    let Some(filter) = filter else {
        return Ok(None);
    };
    let Some(key) = candidate_cache_key(path, filter) else {
        return Ok(None);
    };

    let generation = state.generation.load(Ordering::Relaxed);
    if let Ok(cache) = state.candidate_cache.lock() {
        if let Some(entry) = cache.as_ref() {
            if entry.key == key && entry.generation == generation {
                return Ok(Some(Arc::clone(&entry.candidates)));
            }
        }
    }

    let board = crate::dto::filter_to_board_filter(filter)
        .expect("board filter present whenever the cache key resolves");
    let metadata = filter_to_metadata_query(filter);
    let ids = db
        .position_candidate_ids(&board, &metadata)
        .map_err(cmd_error)?;
    let ids = Arc::new(ids);

    if let Ok(mut cache) = state.candidate_cache.lock() {
        *cache = Some(CandidateCacheEntry {
            key,
            generation,
            candidates: Arc::clone(&ids),
        });
    }
    Ok(Some(ids))
}

#[tauri::command]
pub async fn query_games(
    app: tauri::AppHandle,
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
    let hook_app = app.clone();
    let dto: GamesPageDto = tauri::async_runtime::spawn_blocking(move || {
        let state = hook_app.state::<AppState>();
        let result = (|| -> Result<GamesPageDto, CommandError> {
            let mut db = Database::open_reader(open_path).map_err(cmd_error)?;
            attach_rebuild_hooks(&mut db, &hook_app, &state, &path);
            let outcome = (|| {
                let metadata = filter_to_metadata_query(&query.filter);
                let candidates = selector_candidates(&mut db, &state, &path, Some(&query.filter))?;
                let limit = query.limit.min(500);
                let params = chess_browser_core::ListParams {
                    sort: &query.sort_column,
                    descending: query.descending,
                    offset: query.offset,
                    limit,
                    include_total: query.include_total,
                };
                let (total, games) = match candidates.as_ref().map(|v| v.as_slice()) {
                    None => db.list_games_page(&metadata, params).map_err(cmd_error)?,
                    Some(candidates) => db
                        .list_games_page_candidates(&metadata, candidates, params)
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
            })();
            detach_rebuild_hooks(&state, &hook_app, &path);
            outcome
        })();
        result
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

// Tauri commands keep flat parameters: each maps 1:1 to a frontend invoke()
// argument, so grouping them into a struct would change the IPC payload shape.
#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub async fn query_game_ids(
    app: tauri::AppHandle,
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
    let hook_app = app.clone();
    let dto: GameIdsPageDto = tauri::async_runtime::spawn_blocking(move || {
        let state = hook_app.state::<AppState>();
        let result = (|| -> Result<GameIdsPageDto, CommandError> {
            let mut db = Database::open_reader(open_path).map_err(cmd_error)?;
            attach_rebuild_hooks(&mut db, &hook_app, &state, &path);
            let outcome = (|| {
                let metadata = filter
                    .as_ref()
                    .map(filter_to_metadata_query)
                    .unwrap_or_default();
                let sort_column = sort_column.unwrap_or_else(|| "date".to_string());
                let descending = descending.unwrap_or(false);
                let candidates = selector_candidates(&mut db, &state, &path, filter.as_ref())?;
                let limit = limit.min(10_000);
                let (total, ids) = db
                    .page_game_ids(
                        &metadata,
                        candidates.as_ref().map(|v| v.as_slice()),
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
            })();
            detach_rebuild_hooks(&state, &hook_app, &path);
            outcome
        })();
        result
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

/// Aborts an in-flight lazy index rebuild for the given database. The rebuild
/// stops between work units; the database stays flagged dirty so the next
/// board search retries from scratch.
#[tauri::command]
pub async fn cancel_index_rebuild(
    state: tauri::State<'_, crate::AppState>,
    path: String,
) -> Result<bool, CommandError> {
    let registry = state
        .rebuild_cancels
        .lock()
        .map_err(|_| CommandError::new("task_failed", "Rebuild registry poisoned"))?;
    if let Some(cancel) = registry.get(&path) {
        cancel.store(true, Ordering::Relaxed);
        return Ok(true);
    }
    Ok(false)
}

/// Counts for a selection without materializing it: total size plus how many
/// rows are deletable/restorable. All-matching selections are resolved with
/// SQL COUNTs so multi-million-game selections stay cheap.
#[tauri::command]
pub async fn selection_stats(
    app: tauri::AppHandle,
    state: tauri::State<'_, crate::AppState>,
    path: String,
    selector: GameSelectorDto,
) -> Result<SelectionStatsDto, CommandError> {
    if crate::pgn::is_pgn_path(&path) {
        // PGN has no soft delete: every matched game counts as deletable.
        let sessions = state.pgn_sessions.clone();
        return tauri::async_runtime::spawn_blocking(move || {
            sessions
                .with(&path, |db| {
                    crate::pgn::resolve_pgn_selector(db, &selector).map(|ids| SelectionStatsDto {
                        total: ids.len() as u64,
                        deletable: ids.len() as u64,
                        restorable: 0,
                    })
                })
                .map_err(cmd_error)
        })
        .await
        .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))?;
    }
    let hook_app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let state = hook_app.state::<AppState>();
        let result = (|| -> Result<SelectionStatsDto, CommandError> {
            let mut db =
                Database::open_reader(Path::new(&path).to_path_buf()).map_err(cmd_error)?;
            attach_rebuild_hooks(&mut db, &hook_app, &state, &path);
            let outcome = compute_selection_stats(&mut db, &selector);
            detach_rebuild_hooks(&state, &hook_app, &path);
            outcome
        })();
        result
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
                .as_deref()
                .map(filter_to_metadata_query)
                .unwrap_or_default();
            let excluded: Vec<CbdbGameId> = exclude_ids.iter().copied().map(CbdbGameId).collect();
            match filter
                .as_deref()
                .and_then(crate::dto::filter_to_board_filter)
            {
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
                .as_deref()
                .map(filter_to_metadata_query)
                .unwrap_or_default();
            let excluded: Vec<CbdbGameId> = exclude_ids.iter().copied().map(CbdbGameId).collect();
            match filter
                .as_deref()
                .and_then(crate::dto::filter_to_board_filter)
            {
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

/// Serializes an entity list straight into an IPC response. Returning the
/// pre-built response avoids cloning a potentially six-figure entry vec per
/// request; the cached `Arc` keeps repeated tab activations allocation-free.
fn entities_response<T: serde::Serialize>(
    entries: &[T],
) -> Result<tauri::ipc::Response, CommandError> {
    let json = serde_json::to_string(entries).map_err(|e| {
        CommandError::new(
            "serialization_error",
            format!("Failed to serialize entities: {e}"),
        )
    })?;
    Ok(tauri::ipc::Response::new(json))
}

#[tauri::command]
pub async fn list_players(
    state: tauri::State<'_, crate::AppState>,
    path: String,
) -> Result<tauri::ipc::Response, CommandError> {
    if let Some(cached) = state.entity_cache.cached_players(&path) {
        return entities_response(&cached);
    }
    if crate::pgn::is_pgn_path(&path) {
        let sessions = state.pgn_sessions.clone();
        let cache_key = path.clone();
        let entries = tauri::async_runtime::spawn_blocking(move || {
            sessions
                .with(&path, |db| Ok(db.list_players()))
                .map_err(cmd_error)
        })
        .await
        .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))??;
        let entries = Arc::new(entries);
        state
            .entity_cache
            .store_players(&cache_key, Arc::clone(&entries));
        return entities_response(&entries);
    }
    let open_path = Path::new(&path).to_path_buf();
    let entries = tauri::async_runtime::spawn_blocking(move || {
        let db = Database::open_reader(open_path).map_err(cmd_error)?;
        db.list_players().map_err(cmd_error)
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))??;
    let entries = Arc::new(entries);
    state
        .entity_cache
        .store_players(&path, Arc::clone(&entries));
    entities_response(&entries)
}

#[tauri::command]
pub async fn list_events(
    state: tauri::State<'_, crate::AppState>,
    path: String,
) -> Result<tauri::ipc::Response, CommandError> {
    if let Some(cached) = state.entity_cache.cached_events(&path) {
        return entities_response(&cached);
    }
    if crate::pgn::is_pgn_path(&path) {
        let sessions = state.pgn_sessions.clone();
        let cache_key = path.clone();
        let entries = tauri::async_runtime::spawn_blocking(move || {
            sessions
                .with(&path, |db| Ok(db.list_events()))
                .map_err(cmd_error)
        })
        .await
        .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))??;
        let entries = Arc::new(entries);
        state
            .entity_cache
            .store_events(&cache_key, Arc::clone(&entries));
        return entities_response(&entries);
    }
    let open_path = Path::new(&path).to_path_buf();
    let entries = tauri::async_runtime::spawn_blocking(move || {
        let db = Database::open_reader(open_path).map_err(cmd_error)?;
        db.list_events().map_err(cmd_error)
    })
    .await
    .map_err(|e| CommandError::new("task_failed", format!("Task panicked: {e}")))??;
    let entries = Arc::new(entries);
    state.entity_cache.store_events(&path, Arc::clone(&entries));
    entities_response(&entries)
}

/// Reports what the shared entity cache currently stores for `path`. Pure
/// state read, so no blocking task is needed.
#[tauri::command]
pub fn db_cache_info(state: tauri::State<'_, crate::AppState>, path: String) -> DbCacheInfoDto {
    match state.entity_cache.info(&path) {
        Some(info) => DbCacheInfoDto {
            players_cached: info.players_cached,
            events_cached: info.events_cached,
            player_entries: info.player_entries as u64,
            event_entries: info.event_entries as u64,
            estimated_bytes: info.estimated_bytes,
        },
        None => DbCacheInfoDto {
            players_cached: false,
            events_cached: false,
            player_entries: 0,
            event_entries: 0,
            estimated_bytes: 0,
        },
    }
}

/// Drops the entity cache for `path` and broadcasts `db-cache-cleared` so
/// every window (including the caller) forgets its JS-side snapshot and can
/// reload an open pane from fresh queries.
#[tauri::command]
pub fn clear_db_cache(
    app: tauri::AppHandle,
    state: tauri::State<'_, crate::AppState>,
    path: String,
) -> Result<(), CommandError> {
    state.entity_cache.drop_paths(std::slice::from_ref(&path));
    state.pgn_sessions.drop_paths(std::slice::from_ref(&path));
    app.emit("db-cache-cleared", serde_json::json!({ "path": path }))
        .map_err(|e| {
            CommandError::new(
                "task_failed",
                format!("Could not broadcast cache clear: {e}"),
            )
        })?;
    Ok(())
}
