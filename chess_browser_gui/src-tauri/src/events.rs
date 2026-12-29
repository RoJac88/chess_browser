//! Typed events: the single registry backing both the Rust emit side and the
//! generated `events` object in `chess_browser_gui/src/bindings.ts`. Wire
//! names match the historical hand-rolled strings (event struct names
//! kebab-case to them; `OpenSettings` overrides to preserve `cb-open-settings`).
//! Every payload type must derive `Serialize + Deserialize + Clone + Type`
//! because `tauri_specta::Event` requires all four.

use serde::{Deserialize, Serialize};
use specta::Type;
use tauri_specta::Event;

use chess_browser_core::config::ConfigPatch;

use crate::dto::{ClipboardChangedDto, GamesChangedDto, TaskDto};

// --- Backend-emitted events -------------------------------------------------

/** A background task changed (progress, status, result). */
#[derive(Clone, Serialize, Deserialize, Type, Event)]
pub struct TaskUpdated(pub TaskDto);

/** A finished task was removed from the registry (single remove or clear
 * finished). Payload is the removed task's id. */
#[derive(Clone, Serialize, Deserialize, Type, Event)]
#[specta(type = specta_typescript::Number)]
pub struct TaskRemoved(pub u64);

/** Games of one database changed (insert/delete/restore/copy/paste); every
 * window with that path open reloads its queries. */
#[derive(Clone, Serialize, Deserialize, Type, Event)]
pub struct GamesChanged(pub GamesChangedDto);

/** A clipboard pane's source content changed. */
#[derive(Clone, Serialize, Deserialize, Type, Event)]
pub struct ClipboardChanged(pub ClipboardChangedDto);

/** A configuration patch was applied (also broadcast to the emitting
 * window); listeners mutate exactly the changed keys. */
#[derive(Clone, Serialize, Deserialize, Type, Event)]
pub struct ConfigChanged(pub ConfigPatch);

/** The set of board-state windows changed (opened or destroyed). Payload
 * carries no data — the payload is JSON `null`. */
#[derive(Clone, Serialize, Deserialize, Type, Event)]
pub struct BoardStatesChanged(pub ());

/** The user confirmed quitting despite active background tasks; the main
 * window may now close. Payload carries no data — JSON `null`. */
#[derive(Clone, Serialize, Deserialize, Type, Event)]
pub struct AppCloseRequested(pub ());

/** The shared entity cache for `path` was dropped. */
#[derive(Clone, Serialize, Deserialize, Type, Event)]
#[serde(rename_all = "camelCase")]
pub struct DbCacheClearedDto {
	pub path: String,
}

#[derive(Clone, Serialize, Deserialize, Type, Event)]
pub struct DbCacheCleared(pub DbCacheClearedDto);

/** Throttled progress of a lazy index rebuild replaying the database. */
#[derive(Clone, Serialize, Deserialize, Type, Event)]
#[serde(rename_all = "camelCase")]
pub struct IndexRebuildProgressDto {
	pub path: String,
	#[specta(type = specta_typescript::Number)]
	pub games_done: u64,
	#[specta(type = specta_typescript::Number)]
	pub games_total: u64,
}

#[derive(Clone, Serialize, Deserialize, Type, Event)]
pub struct IndexRebuildProgress(pub IndexRebuildProgressDto);

/** The rebuild phase for `path` is over (whether or not it completed). */
#[derive(Clone, Serialize, Deserialize, Type, Event)]
#[serde(rename_all = "camelCase")]
pub struct IndexRebuildFinishedDto {
	pub path: String,
}

#[derive(Clone, Serialize, Deserialize, Type, Event)]
pub struct IndexRebuildFinished(pub IndexRebuildFinishedDto);

/** Progress of the app update being installed, throttled while it downloads. */
#[derive(Clone, Serialize, Deserialize, Type, Event)]
#[serde(rename_all = "camelCase")]
pub struct UpdateProgressDto {
	#[specta(type = specta_typescript::Number)]
	pub downloaded: u64,
	/// Missing when the server does not announce a size.
	#[specta(type = Option<specta_typescript::Number>)]
	pub total: Option<u64>,
	/// The download is complete and the installer is running.
	pub installing: bool,
}

#[derive(Clone, Serialize, Deserialize, Type, Event)]
pub struct UpdateProgress(pub UpdateProgressDto);

// --- Frontend-emitted events ------------------------------------------------
// No backend producer; the payload types live here only so both sides share
// the generated shapes from `bindings.ts`.

/** One companion-file rename of a ChessBase database. */
#[derive(Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RenamedPathDto {
	#[serde(rename = "from")]
	pub from_path: String,
	pub to: String,
}

/** Filesystem changes affecting chess databases: windows holding one open
 * react (main window reverts, panes error out, editors refuse saves). */
#[derive(Clone, Serialize, Deserialize, Type, Event)]
#[serde(rename_all = "camelCase")]
pub struct DatabasesChangedDto {
	/// Paths that no longer exist on disk (trashed or permanently deleted).
	pub deleted_paths: Vec<String>,
	/// Paths that were moved or renamed.
	pub renamed_paths: Vec<RenamedPathDto>,
}

#[derive(Clone, Serialize, Deserialize, Type, Event)]
pub struct DatabasesChanged(pub DatabasesChangedDto);

/** A pane asks the main window to open the Settings modal (e.g. the Book tab
 * prompting for a reference database). Payload carries no data — JSON `null`. */
#[derive(Clone, Serialize, Deserialize, Type, Event)]
#[tauri_specta(event_name = "cb-open-settings")]
pub struct OpenSettings(pub ());

/** A database failed to open; the explorer marks the entry with the error. */
#[derive(Clone, Serialize, Deserialize, Type, Event)]
#[serde(rename_all = "camelCase")]
pub struct DatabaseOpenFailedDto {
	pub path: String,
	pub code: String,
	pub message: String,
}

#[derive(Clone, Serialize, Deserialize, Type, Event)]
pub struct DatabaseOpenFailed(pub DatabaseOpenFailedDto);
