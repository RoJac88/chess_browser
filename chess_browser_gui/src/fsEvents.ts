import { events } from "./bindings";

import type {
	DatabasesChangedPayload,
	DbCacheClearedPayload,
} from "./commands";

export type { DatabasesChangedPayload, DbCacheClearedPayload };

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
	return events.databasesChanged
		.emit({
			deletedPaths: payload.deletedPaths,
			renamedPaths: payload.renamedPaths,
		})
		.catch(() => {});
}

export { displayNameFromPath } from "./lib/path";
