//! Tracker settings commands: CRUD over the global tracker store plus the
//! per-database associations. Actual runs happen through the task system
//! (see `tasks::create_tracker_run_task`); this module only reads run state.

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use chess_browser_core::{
    GameFilters, Provider, RUN_LEASE_TTL_SECS, TrackerId, TrackerSpec, TrackerStore,
    is_database_dir, normalize_broadcast_id, provider_for, purge_tracker_from_databases,
    validate_filters,
};

use crate::error::{CommandError, cmd_error, task_panicked};
use crate::tracker_dto::{
    BroadcastSummaryDto, DatabaseTrackerDto, ExtraKindDto, ExtraOptionDto, ProviderDto,
    ResourceTypeDto, TimeControlDto, TopBroadcastsDto, TrackerCapabilitiesDto, TrackerDto,
    TrackerInputDto, VariantDto,
};

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs() as i64)
        .unwrap_or(0)
}

/// Turns the wire spec into a validated core spec, enforcing the provider /
/// resource combinations the CLI also enforces.
fn build_spec(input: &TrackerInputDto) -> Result<TrackerSpec, CommandError> {
    let provider = input.provider.to_core();
    let filters = input.spec.filters.to_core();
    match input.spec.resource_type {
        ResourceTypeDto::PlayerGames => {
            let username = input
                .spec
                .username
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .ok_or_else(|| {
                    CommandError::new("tracker_error", "A player username is required")
                })?;
            Ok(TrackerSpec::player_games(username, filters))
        }
        ResourceTypeDto::BroadcastGames => {
            if provider != Provider::Lichess {
                return Err(CommandError::new(
                    "tracker_error",
                    "Broadcast trackers are only supported by Lichess",
                ));
            }
            let raw = input
                .spec
                .broadcast
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .ok_or_else(|| {
                    CommandError::new("tracker_error", "A broadcast id or URL is required")
                })?;
            let id = normalize_broadcast_id(raw).ok_or_else(|| {
                CommandError::new(
                    "tracker_error",
                    format!(
                        "Invalid broadcast '{raw}' (expected an id or lichess.org/broadcast URL)"
                    ),
                )
            })?;
            Ok(TrackerSpec::broadcast_games(id, filters))
        }
    }
}

fn ensure_filters_supported(provider: Provider, spec: &TrackerSpec) -> Result<(), CommandError> {
    let capabilities = provider_for(provider).capabilities(spec);
    validate_filters(spec, &capabilities).map_err(cmd_error)
}

#[tauri::command]
#[specta::specta]
pub async fn list_trackers() -> Result<Vec<TrackerDto>, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let store = TrackerStore::open_default().map_err(cmd_error)?;
        let entries = store.list_trackers_with_associations().map_err(cmd_error)?;
        Ok(entries
            .into_iter()
            .map(|entry| TrackerDto::from_core(entry.tracker, &entry.associations))
            .collect())
    })
    .await
    .map_err(task_panicked)?
}

/// Trackers associated with one database, with due state, for the database
/// pane's banner, toolbar badge and manage dialog.
#[tauri::command]
#[specta::specta]
pub async fn list_database_trackers(
    db_path: String,
) -> Result<Vec<DatabaseTrackerDto>, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let store = TrackerStore::open_default().map_err(cmd_error)?;
        let associations = store
            .associations_for_database(Path::new(&db_path))
            .map_err(cmd_error)?;
        let now = now_secs();
        let mut rows = Vec::with_capacity(associations.len());
        for association in associations {
            if let Some(tracker) = store
                .get_tracker(association.tracker_id)
                .map_err(cmd_error)?
            {
                let running_since = store
                    .running_since(tracker.id, now, RUN_LEASE_TTL_SECS)
                    .map_err(cmd_error)?;
                rows.push(DatabaseTrackerDto::from_core(
                    &tracker,
                    &association,
                    now,
                    running_since,
                ));
            }
        }
        Ok(rows)
    })
    .await
    .map_err(task_panicked)?
}

#[tauri::command]
#[specta::specta]
pub async fn create_tracker(input: TrackerInputDto) -> Result<TrackerDto, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let provider = input.provider.to_core();
        let spec = build_spec(&input)?;
        ensure_filters_supported(provider, &spec)?;
        let store = TrackerStore::open_default().map_err(cmd_error)?;
        let tracker = store
            .create_tracker(
                input.name.trim(),
                provider,
                &spec,
                input.stale_after_secs,
                now_secs(),
            )
            .map_err(cmd_error)?;
        Ok(TrackerDto::from_core(tracker, &[]))
    })
    .await
    .map_err(task_panicked)?
}

#[tauri::command]
#[specta::specta]
pub async fn update_tracker(
    id: u32,
    input: TrackerInputDto,
) -> Result<TrackerDto, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let provider = input.provider.to_core();
        let spec = build_spec(&input)?;
        ensure_filters_supported(provider, &spec)?;
        let store = TrackerStore::open_default().map_err(cmd_error)?;
        let existing = store.get_tracker(TrackerId(i64::from(id))).map_err(cmd_error)?.ok_or_else(|| {
            CommandError::new("tracker_error", format!("Tracker {id} not found"))
        })?;
        if existing.provider != provider {
            return Err(CommandError::new(
                "tracker_error",
                "A tracker's provider cannot be changed; delete and recreate it",
            ));
        }
        let tracker = store
            .update_tracker(
                TrackerId(i64::from(id)),
                input.name.trim(),
                &spec,
                input.stale_after_secs,
                now_secs(),
            )
            .map_err(cmd_error)?;
        let associations = store.associations_for_tracker(TrackerId(i64::from(id))).map_err(cmd_error)?;
        Ok(TrackerDto::from_core(tracker, &associations))
    })
    .await
    .map_err(task_panicked)?
}

#[tauri::command]
#[specta::specta]
pub async fn delete_tracker(id: u32) -> Result<(), CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let store = TrackerStore::open_default().map_err(cmd_error)?;
        purge_tracker_from_databases(&store, TrackerId(i64::from(id))).map_err(cmd_error)?;
        store.delete_tracker(TrackerId(i64::from(id))).map_err(cmd_error)?;
        Ok(())
    })
    .await
    .map_err(task_panicked)?
}

#[tauri::command]
#[specta::specta]
pub async fn associate_tracker(id: u32, db_path: String) -> Result<(), CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        if !is_database_dir(Path::new(&db_path)) {
            return Err(CommandError::new(
                "tracker_error",
                format!("{db_path} is not a Chess Browser database"),
            ));
        }
        let store = TrackerStore::open_default().map_err(cmd_error)?;
        store
            .associate(TrackerId(i64::from(id)), Path::new(&db_path))
            .map_err(cmd_error)?;
        Ok(())
    })
    .await
    .map_err(task_panicked)?
}

#[tauri::command]
#[specta::specta]
pub async fn disassociate_tracker(id: u32, db_path: String) -> Result<(), CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let store = TrackerStore::open_default().map_err(cmd_error)?;
        store
            .disassociate(TrackerId(i64::from(id)), Path::new(&db_path))
            .map_err(cmd_error)?;
        Ok(())
    })
    .await
    .map_err(task_panicked)?
}

/// Filter capabilities for a provider/resource pair, so the dialog only
/// offers fields the backend can actually represent.
#[tauri::command]
#[specta::specta]
pub fn get_tracker_capabilities(
    provider: ProviderDto,
    resource: ResourceTypeDto,
) -> TrackerCapabilitiesDto {
    let provider = provider.to_core();
    let spec = match resource {
        ResourceTypeDto::PlayerGames => {
            TrackerSpec::player_games("", GameFilters::default())
        }
        ResourceTypeDto::BroadcastGames => {
            TrackerSpec::broadcast_games("", GameFilters::default())
        }
    };
    let capabilities = provider_for(provider).capabilities(&spec);
    TrackerCapabilitiesDto {
        supports_incremental: capabilities.supports_incremental,
        player_scoped: capabilities.player_scoped,
        supports_rated: capabilities.supports_rated,
        time_controls: capabilities
            .time_controls
            .iter()
            .copied()
            .map(TimeControlDto::from_core)
            .collect(),
        variants: capabilities
            .variants
            .iter()
            .copied()
            .map(VariantDto::from_core)
            .collect(),
        extra: capabilities
            .extra
            .iter()
            .map(|option| ExtraOptionDto {
                key: option.key.to_string(),
                kind: ExtraKindDto::from_core(option.kind),
                description: option.description.to_string(),
            })
            .collect(),
    }
}

/// Discover Lichess broadcasts for the picker: official list by default,
/// server-side search when `query` is set. Runs on a blocking thread since
/// it performs network I/O through the shared core transport.
#[tauri::command]
#[specta::specta]
pub async fn list_broadcasts(
    query: Option<String>,
    limit: Option<u32>,
) -> Result<Vec<BroadcastSummaryDto>, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let transport = chess_browser_core::UreqTransport::new();
        let limit = limit.unwrap_or(20).clamp(1, 100) as usize;
        let entries =
            chess_browser_core::list_broadcasts(query.as_deref(), limit, &transport)
                .map_err(cmd_error)?;
        Ok(entries
            .iter()
            .map(BroadcastSummaryDto::from_core)
            .collect())
    })
    .await
    .map_err(task_panicked)?
}

/// Paginated browse matching lichess.org/broadcast: active events plus one
/// page of past events. Backs the picker's "Past" tab.
#[tauri::command]
#[specta::specta]
pub async fn list_top_broadcasts(
    page: Option<u32>,
) -> Result<TopBroadcastsDto, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let transport = chess_browser_core::UreqTransport::new();
        let page = chess_browser_core::list_top_broadcasts(page.unwrap_or(1), &transport)
            .map_err(cmd_error)?;
        Ok(TopBroadcastsDto {
            active: page
                .active
                .iter()
                .map(BroadcastSummaryDto::from_core)
                .collect(),
            past: page
                .past
                .iter()
                .map(BroadcastSummaryDto::from_core)
                .collect(),
            current_page: i64::from(page.current_page),
            next_page: page.next_page.map(i64::from),
            previous_page: page.previous_page.map(i64::from),
        })
    })
    .await
    .map_err(task_panicked)?
}
