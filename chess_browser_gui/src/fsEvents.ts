import { emit } from "@tauri-apps/api/event";

export const DATABASES_CHANGED_EVENT = "databases-changed";

/**
 * Emitted (cross-window) when a pane asks the main window to open the
 * Settings modal — e.g. the Book tab prompting for a reference database.
 */
export const OPEN_SETTINGS_EVENT = "cb-open-settings";

export interface DatabasesChangedPayload {
	/** Paths that no longer exist on disk (trashed or permanently deleted). */
	deletedPaths: string[];
	/** Paths that were moved or renamed. */
	renamedPaths: { from: string; to: string }[];
}

/** Emitted after the shared entity cache for a path was cleared. */
export const DB_CACHE_CLEARED_EVENT = "db-cache-cleared";

export interface DbCacheClearedPayload {
	path: string;
}

/**
 * Broadcasts filesystem changes affecting chess databases so that windows
 * holding one open can react (main window reverts, panes show an error,
 * game editors refuse further saves).
 */
export function emitDatabasesChanged(
	payload: DatabasesChangedPayload,
): Promise<void> {
	if (payload.deletedPaths.length === 0 && payload.renamedPaths.length === 0) {
		return Promise.resolve();
	}
	return emit(DATABASES_CHANGED_EVENT, payload).catch(() => {});
}

export function displayNameFromPath(path: string): string {
	const base = path.split(/[\\/]/).pop() ?? path;
	return base.replace(/\.cbdb$/i, "");
}
