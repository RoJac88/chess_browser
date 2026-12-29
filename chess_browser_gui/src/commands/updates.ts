import { commands as gen } from "../bindings";
import { fromRaw, fromResult } from "./error";
import type { AppUpdate } from "./types";

/** Looks for a release newer than the running app. `automatic` marks the
 * check at startup, which development builds skip. */
export function checkForUpdate(automatic: boolean): Promise<AppUpdate | null> {
	return fromResult(gen.checkForUpdate(automatic), { silent: true });
}

/** Downloads and installs the update found by the last check and restarts
 * the app. Rejects with the code `update_blocked` while a game has unsaved
 * changes or a task is running, and `cancelled` after a cancel. */
export function installUpdate(): Promise<void> {
	return fromResult(gen.installUpdate(), { silent: true }).then(() => {});
}

export function cancelUpdateDownload(): Promise<void> {
	return fromRaw(gen.cancelUpdateDownload(), { silent: true }).then(() => {});
}

/** Tells the backend whether this window's game has unsaved changes. */
export function setUnsavedChanges(unsaved: boolean): Promise<void> {
	return fromRaw(gen.setUnsavedChanges(unsaved), { silent: true }).then(
		() => {},
	);
}
