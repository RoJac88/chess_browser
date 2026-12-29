import { createSignal } from "solid-js";
import type { AppUpdate } from "../commands";
import { checkForUpdate } from "../commands";

const SKIPPED_VERSION_KEY = "updates.skippedVersion";

function loadSkippedVersion(): string | null {
	try {
		return localStorage.getItem(SKIPPED_VERSION_KEY);
	} catch {
		return null;
	}
}

const [offeredUpdate, setOfferedUpdate] = createSignal<AppUpdate | null>(null);

/** The update this window's `UpdateDialog` is asking about. */
export { offeredUpdate };

export function dismissUpdate(): void {
	setOfferedUpdate(null);
}

/** Stops the startup check from offering this version again. A newer
 * version, or a check from Settings, still opens the dialog. */
export function skipUpdate(version: string): void {
	try {
		localStorage.setItem(SKIPPED_VERSION_KEY, version);
	} catch {
		// Not remembered: it is offered again at the next start.
	}
	dismissUpdate();
}

/** The check at startup: silent unless there is something to offer, so
 * being offline is not an error. */
export async function checkForUpdateAtStartup(): Promise<void> {
	try {
		const update = await checkForUpdate(true);
		if (update && update.version !== loadSkippedVersion()) {
			setOfferedUpdate(update);
		}
	} catch (error) {
		console.warn("[updates] startup check failed", error);
	}
}

/** A check the user asked for: also offers a skipped version, and rejects
 * when the check fails. */
export async function checkForUpdateNow(): Promise<AppUpdate | null> {
	const update = await checkForUpdate(false);
	setOfferedUpdate(update);
	return update;
}
