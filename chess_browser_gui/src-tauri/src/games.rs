use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use chess_browser_core::crosstable::{Crosstable, crosstable};
use tauri_specta::Event;
use chess_browser_core::{CbdbGameId, CbhQueryable, Database, DbKind, EventEntry, MetadataQueryable, PgnQueryable, PlayerEntry, is_chessbase_path};
use tauri::Manager;

use crate::dto::{
    filter_to_metadata_query, to_dto, FilterDto, GameIdsPageDto, GameRecordDto, GameSelectorDto,
    GamesPageDto, GamesQueryDto, SelectionStatsDto,
};
use crate::error::{cmd_error, CommandError, task_panicked};
use crate::{AppState, CandidateCacheEntry};

/// Centralizes runtime `DbKind` detection so queries, listings and selection
/// stats share the same probe (mirrors `AnyDatabase::detect` but avoids
/// opening the database just to classify the path).
fn db_kind_for_path(path: &str) -> DbKind {
    if is_chessbase_path(Path::new(path)) {
        DbKind::Cbh
    } else if crate::pgn::is_pgn_path(path) {
        DbKind::Pgn
    } else {
        DbKind::Cbdb
    }
}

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
        crate::events::IndexRebuildProgress(crate::events::IndexRebuildProgressDto {
            path: event_path.clone(),
            games_done: progress.games_done,
            games_total: progress.games_total,
        })
        .emit(&emitter)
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
    let _ = crate::events::IndexRebuildFinished(crate::events::IndexRebuildFinishedDto {
        path: path.to_string(),
    })
    .emit(app);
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
#[specta::specta]
pub async fn query_games(
    app: tauri::AppHandle,
    state: tauri::State<'_, crate::AppState>,
    path: String,
    query: GamesQueryDto,
) -> Result<GamesPageDto, CommandError> {
    // PGN / CBH have their own session caches and no position index; route
    // through the capability traits (`PgnQueryable` / `CbhQueryable`) so the
    // same `GamesQueryDto` shape works for every container.
    match db_kind_for_path(&path) {
        DbKind::Pgn => {
            let sessions = state.inner().pgn_sessions.clone();
            let _permit = state
                .page_permits
                .acquire()
                .await
                .map_err(|e| CommandError::new("task_failed", format!("Semaphore closed: {e}")))?;
            let dto: GamesPageDto = tauri::async_runtime::spawn_blocking(
                move || -> Result<GamesPageDto, CommandError> {
                    let crate::dto::GamesQueryDto {
                        filter,
                        limit,
                        offset,
                        sort_column,
                        descending,
                        include_total,
                    } = query;
                    let metadata = filter_to_metadata_query(&filter);
                    // Board filters have no PGN counterpart — silently ignore, matching
                    // the historical `pgn_query_games` semantics (selection resolution
                    // still rejects board filters via `resolve_pgn_selector`).
                    let params = chess_browser_core::ListParams {
                        sort: &sort_column,
                        descending,
                        offset,
                        limit: limit.min(500),
                        include_total,
                    };
                    let page = sessions
                        .with(&path, |db| Ok(PgnQueryable::pgn_page_games(db, &metadata, params)))
                        .map_err(cmd_error)?;
                    Ok(GamesPageDto {
                        total: u64::from(page.total),
                        offset,
                        games: page.games.into_iter().map(crate::dto::pgn_to_dto).collect(),
                    })
                },
            )
            .await
            .map_err(task_panicked)??;
            return Ok(dto);
        }
        DbKind::Cbh => {
            let sessions = state.inner().chessbase_sessions.clone();
            let _permit = state
                .page_permits
                .acquire()
                .await
                .map_err(|e| CommandError::new("task_failed", format!("Semaphore closed: {e}")))?;
            let dto: GamesPageDto = tauri::async_runtime::spawn_blocking(
                move || -> Result<GamesPageDto, CommandError> {
                    let crate::dto::GamesQueryDto {
                        filter,
                        limit,
                        offset,
                        sort_column,
                        descending,
                        include_total,
                    } = query;
                    let metadata = filter_to_metadata_query(&filter);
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
                },
            )
            .await
            .map_err(task_panicked)??;
            return Ok(dto);
        }
        DbKind::Cbdb => {}
    }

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
                    None => MetadataQueryable::page_games(&db, &metadata, params).map_err(cmd_error)?,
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
    .map_err(task_panicked)??;

    Ok(dto)
}

// Tauri commands keep flat parameters: each maps 1:1 to a frontend invoke()
// argument, so grouping them into a struct would change the IPC payload shape.
#[allow(clippy::too_many_arguments)]
#[tauri::command]
#[specta::specta]
pub async fn query_game_ids(
    app: tauri::AppHandle,
    state: tauri::State<'_, crate::AppState>,
    path: String,
    filter: Option<FilterDto>,
    sort_column: Option<String>,
    descending: Option<bool>,
    offset: u32,
    limit: u32,
) -> Result<GameIdsPageDto, CommandError> {
    // The IPC/TS contract is `number`: game-list offsets cannot approach the
    // u32 range, so the command takes u32 and widens infallibly for the
    // core query APIs (which stay u64).
    let offset = u64::from(offset);
    // PGN / CBH have no position index; return metadata-only ids via their
    // `*Queryable` traits. CBDB keeps the candidate-cache + SQLite path.
    match db_kind_for_path(&path) {
        DbKind::Pgn => {
            let sessions = state.inner().pgn_sessions.clone();
            let _permit = state
                .page_permits
                .acquire()
                .await
                .map_err(|e| CommandError::new("task_failed", format!("Semaphore closed: {e}")))?;
            let dto: GameIdsPageDto = tauri::async_runtime::spawn_blocking(
                move || -> Result<GameIdsPageDto, CommandError> {
                    let metadata = filter
                        .as_ref()
                        .map(filter_to_metadata_query)
                        .unwrap_or_default();
                    let sort_column = sort_column.unwrap_or_else(|| "date".to_string());
                    let descending = descending.unwrap_or(false);
                    // PGN ignores board filters for consistency with `pgn_query_games`.
                    let (total, games) = sessions
                        .with(&path, |db| {
                            let params = chess_browser_core::ListParams {
                                sort: &sort_column,
                                descending,
                                offset,
                                limit: limit.min(10_000),
                                include_total: true,
                            };
                            let page = PgnQueryable::pgn_page_games(db, &metadata, params);
                            Ok((u64::from(page.total), page.games.into_iter().map(|g| g.id.into()).collect::<Vec<u32>>()))
                        })
                        .map_err(cmd_error)?;
                    Ok(GameIdsPageDto {
                        total,
                        offset,
                        ids: games,
                    })
                },
            )
            .await
            .map_err(task_panicked)??;
            return Ok(dto);
        }
        DbKind::Cbh => {
            let sessions = state.inner().chessbase_sessions.clone();
            let _permit = state
                .page_permits
                .acquire()
                .await
                .map_err(|e| CommandError::new("task_failed", format!("Semaphore closed: {e}")))?;
            let dto: GameIdsPageDto = tauri::async_runtime::spawn_blocking(
                move || -> Result<GameIdsPageDto, CommandError> {
                    let metadata = filter
                        .as_ref()
                        .map(filter_to_metadata_query)
                        .unwrap_or_default();
                    let sort_column = sort_column.unwrap_or_else(|| "date".to_string());
                    let descending = descending.unwrap_or(false);
                    let (total, games) = sessions
                        .with(&path, |db| {
                            let params = chess_browser_core::ListParams {
                                sort: &sort_column,
                                descending,
                                offset,
                                limit: limit.min(10_000),
                                include_total: true,
                            };
                            let (total, games) = CbhQueryable::cbh_page_games(db, &metadata, params);
                            Ok((total, games.into_iter().map(|g| g.id.into()).collect::<Vec<u32>>()))
                        })
                        .map_err(cmd_error)?;
                    Ok(GameIdsPageDto {
                        total,
                        offset,
                        ids: games,
                    })
                },
            )
            .await
            .map_err(task_panicked)??;
            return Ok(dto);
        }
        DbKind::Cbdb => {}
    }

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
    .map_err(task_panicked)??;

    Ok(dto)
}

/// Aborts an in-flight lazy index rebuild for the given database. The rebuild
/// stops between work units; the database stays flagged dirty so the next
/// board search retries from scratch.
#[tauri::command]
#[specta::specta]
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

/// Whether every game of the database at `path` has its opening, so the
/// game list's opening columns are complete. False only for a CBDB whose
/// games predate opening classification (or were classified with other
/// opening data) until its `classify-openings` task runs; PGN files are
/// classified as they are read and ChessBase files carry ECO codes.
#[tauri::command]
#[specta::specta]
pub async fn openings_ready(path: String) -> Result<bool, CommandError> {
    if db_kind_for_path(&path) != DbKind::Cbdb {
        return Ok(true);
    }
    tauri::async_runtime::spawn_blocking(move || {
        let db = Database::open_reader(Path::new(&path).to_path_buf()).map_err(cmd_error)?;
        db.openings_ready().map_err(cmd_error)
    })
    .await
    .map_err(task_panicked)?
}

/// Counts for a selection without materializing it: total size plus how many
/// rows are deletable/restorable. All-matching selections are resolved with
/// SQL COUNTs so multi-million-game selections stay cheap.
#[tauri::command]
#[specta::specta]
pub async fn selection_stats(
    app: tauri::AppHandle,
    state: tauri::State<'_, crate::AppState>,
    path: String,
    selector: GameSelectorDto,
) -> Result<SelectionStatsDto, CommandError> {
    match db_kind_for_path(&path) {
        DbKind::Pgn => {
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
            .map_err(task_panicked)?;
        }
        DbKind::Cbh => {
            // CBH is read-only: nothing is deletable/restorable.
            let sessions = state.chessbase_sessions.clone();
            return tauri::async_runtime::spawn_blocking(move || {
                sessions
                    .with(&path, |db| {
                        let filter = selector.to_core();
                        // Resolve via CbhQueryable page; treat all matched as non-deletable.
                        // Board filters have no CBH index yet — reuse metadata-only path.
                        match &filter {
                            chess_browser_core::GameSelector::Ids { ids } => Ok(SelectionStatsDto {
                                total: ids.len() as u64,
                                deletable: 0,
                                restorable: 0,
                            }),
                            chess_browser_core::GameSelector::AllMatching {
                                filter,
                                exclude_ids,
                            } => {
                                let f = filter
                                    .as_deref()
                                    .map(|f| &f.metadata)
                                    .cloned()
                                    .unwrap_or_default();
                                let page = CbhQueryable::cbh_page_games(
                                    db,
                                    &f,
                                    chess_browser_core::ListParams {
                                        sort: "id",
                                        descending: false,
                                        offset: 0,
                                        limit: u32::MAX,
                                        include_total: true,
                                    },
                                );
                                let mut total = page.0;
                                // Apply exclude_ids adjustment.
                                if !exclude_ids.is_empty() {
                                    let excluded = exclude_ids.len() as u64;
                                    total = total.saturating_sub(excluded);
                                }
                                Ok(SelectionStatsDto {
                                    total,
                                    deletable: 0,
                                    restorable: 0,
                                })
                            }
                        }
                    })
                    .map_err(cmd_error)
            })
            .await
            .map_err(task_panicked)?;
        }
        DbKind::Cbdb => {}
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
    .map_err(task_panicked)?
}

pub(crate) fn compute_selection_stats(
    db: &mut Database,
    selector: &GameSelectorDto,
) -> Result<SelectionStatsDto, CommandError> {
    let stats = selector.to_core().stats(db).map_err(cmd_error)?;
    Ok(SelectionStatsDto {
        total: stats.total,
        deletable: stats.deletable,
        restorable: stats.restorable,
    })
}

/// Applies delete/restore for any selection shape. All-matching selectors are
/// resolved inside SQLite wherever possible.
pub(crate) fn apply_selection_deleted(
    db: &mut Database,
    selector: &GameSelectorDto,
    deleted: bool,
) -> Result<u32, CommandError> {
    selector.to_core().set_deleted(db, deleted).map_err(cmd_error)
}

/// Soft-deletes or restores the games picked by `selector` immediately: the
/// flag flip is a single SQLite update, so it runs inline instead of going
/// through the background task system.
#[tauri::command]
#[specta::specta]
pub async fn set_games_deleted(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    path: String,
    selector: GameSelectorDto,
    deleted: bool,
) -> Result<u32, CommandError> {
    let open_path = Path::new(&path).to_path_buf();
    let count = tauri::async_runtime::spawn_blocking(move || {
        let mut db = Database::open_writer(open_path).map_err(cmd_error)?;
        apply_selection_deleted(&mut db, &selector, deleted)
    })
    .await
    .map_err(task_panicked)??;
    state.bump_generation();
    let _ = crate::events::GamesChanged(crate::dto::GamesChangedDto { path }).emit(&app);
    Ok(count)
}

/// Players tab rows. Returns the cached `Arc` directly instead of a cloned
/// `Vec` so repeated tab activations stay allocation-free apart from JSON
/// serialization; the emitted JSON array shape is unchanged.
#[tauri::command]
#[specta::specta]
pub async fn list_players(
    state: tauri::State<'_, crate::AppState>,
    path: String,
) -> Result<Arc<Vec<PlayerEntry>>, CommandError> {
    if let Some(cached) = state.entity_cache.cached_players(&path) {
        return Ok(cached);
    }
    match db_kind_for_path(&path) {
        DbKind::Pgn => {
            let sessions = state.pgn_sessions.clone();
            let cache_key = path.clone();
            let entries = tauri::async_runtime::spawn_blocking(move || {
                sessions
                    .with(&path, |db| Ok(PgnQueryable::pgn_list_players(db)))
                    .map_err(cmd_error)
            })
            .await
            .map_err(task_panicked)??;
            let entries = Arc::new(entries);
            state
                .entity_cache
                .store_players(&cache_key, Arc::clone(&entries));
            return Ok(entries);
        }
        DbKind::Cbh => {
            let sessions = state.chessbase_sessions.clone();
            let cache_key = path.clone();
            let entries = tauri::async_runtime::spawn_blocking(move || {
                sessions
                    .with(&path, |db| Ok(CbhQueryable::cbh_list_players(db)))
                    .map_err(cmd_error)
            })
            .await
            .map_err(task_panicked)??;
            let entries = Arc::new(entries);
            state
                .entity_cache
                .store_players(&cache_key, Arc::clone(&entries));
            return Ok(entries);
        }
        DbKind::Cbdb => {}
    }
    let open_path = Path::new(&path).to_path_buf();
    let entries = tauri::async_runtime::spawn_blocking(move || {
        let db = Database::open_reader(open_path).map_err(cmd_error)?;
        MetadataQueryable::list_players(&db).map_err(cmd_error)
    })
    .await
    .map_err(task_panicked)??;
    let entries = Arc::new(entries);
    state
        .entity_cache
        .store_players(&path, Arc::clone(&entries));
    Ok(entries)
}

/// Events tab rows. Same `Arc` rationale as [`list_players`].
#[tauri::command]
#[specta::specta]
pub async fn list_events(
    state: tauri::State<'_, crate::AppState>,
    path: String,
) -> Result<Arc<Vec<EventEntry>>, CommandError> {
    if let Some(cached) = state.entity_cache.cached_events(&path) {
        return Ok(cached);
    }
    match db_kind_for_path(&path) {
        DbKind::Pgn => {
            let sessions = state.pgn_sessions.clone();
            let cache_key = path.clone();
            let entries = tauri::async_runtime::spawn_blocking(move || {
                sessions
                    .with(&path, |db| Ok(PgnQueryable::pgn_list_events(db)))
                    .map_err(cmd_error)
            })
            .await
            .map_err(task_panicked)??;
            let entries = Arc::new(entries);
            state
                .entity_cache
                .store_events(&cache_key, Arc::clone(&entries));
            return Ok(entries);
        }
        DbKind::Cbh => {
            let sessions = state.chessbase_sessions.clone();
            let cache_key = path.clone();
            let entries = tauri::async_runtime::spawn_blocking(move || {
                sessions
                    .with(&path, |db| Ok(CbhQueryable::cbh_list_events(db)))
                    .map_err(cmd_error)
            })
            .await
            .map_err(task_panicked)??;
            let entries = Arc::new(entries);
            state
                .entity_cache
                .store_events(&cache_key, Arc::clone(&entries));
            return Ok(entries);
        }
        DbKind::Cbdb => {}
    }
    let open_path = Path::new(&path).to_path_buf();
    let entries = tauri::async_runtime::spawn_blocking(move || {
        let db = Database::open_reader(open_path).map_err(cmd_error)?;
        MetadataQueryable::list_events(&db).map_err(cmd_error)
    })
    .await
    .map_err(task_panicked)??;
    let entries = Arc::new(entries);
    state.entity_cache.store_events(&path, Arc::clone(&entries));
    Ok(entries)
}

/// The crosstable of the tournament the game belongs to, worked out from the
/// games of the same event.
#[tauri::command]
#[specta::specta]
pub async fn load_crosstable(
    state: tauri::State<'_, crate::AppState>,
    path: String,
    game_id: u32,
) -> Result<Crosstable, CommandError> {
    let pgn_sessions = state.pgn_sessions.clone();
    let chessbase_sessions = state.chessbase_sessions.clone();
    let _permit = state
        .page_permits
        .acquire()
        .await
        .map_err(|e| CommandError::new("task_failed", format!("Semaphore closed: {e}")))?;
    tauri::async_runtime::spawn_blocking(move || {
        match db_kind_for_path(&path) {
            DbKind::Pgn => pgn_sessions.with(&path, |db| crosstable(db, game_id)),
            DbKind::Cbh => chessbase_sessions.with(&path, |db| crosstable(db, game_id)),
            DbKind::Cbdb => Database::open_reader(Path::new(&path).to_path_buf())
                .and_then(|db| crosstable(&db, game_id)),
        }
        .map_err(cmd_error)
    })
    .await
    .map_err(task_panicked)?
}

/// Reports what the shared entity cache currently stores for `path`. Pure
/// state read, so no blocking task is needed. A missing slot reports the
/// documented all-zeros "nothing cached" value.
#[tauri::command]
#[specta::specta]
pub fn db_cache_info(
    state: tauri::State<'_, crate::AppState>,
    path: String,
) -> crate::entity_cache::EntityCacheInfo {
    state.entity_cache.info(&path).unwrap_or_default()
}

/// Drops the entity cache for `path` and broadcasts `db-cache-cleared` so
/// every window (including the caller) forgets its JS-side snapshot and can
/// reload an open pane from fresh queries.
#[tauri::command]
#[specta::specta]
pub fn clear_db_cache(
    app: tauri::AppHandle,
    state: tauri::State<'_, crate::AppState>,
    path: String,
) -> Result<(), CommandError> {
    state.entity_cache.drop_paths(std::slice::from_ref(&path));
    state.pgn_sessions.drop_paths(std::slice::from_ref(&path));
    state.chessbase_sessions.drop_paths(std::slice::from_ref(&path));
    crate::events::DbCacheCleared(crate::events::DbCacheClearedDto {
        path: path.clone(),
    })
    .emit(&app)
    .map_err(|e| {
        CommandError::new(
            "task_failed",
            format!("Could not broadcast cache clear: {e}"),
        )
    })?;
    Ok(())
}
