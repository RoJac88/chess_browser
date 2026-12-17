import { createTrackerRunTask, extractError } from "../commands";
import { showError } from "../notify";
import { openTasksTab } from "../stores/tasksStore";

export interface TrackerToRun {
	trackerId: number;
	name: string;
}

export interface RunTrackersOptions {
	/** Optional busy-guard: return false to skip (a run is already queued). */
	begin?: () => boolean;
	/** Called in `finally` when `begin` returned true. */
	end?: () => void;
	/** Run even trackers that are not due (an explicit "run now"). */
	force?: boolean;
}

/**
 * Queues one task per tracker (each run is its own task) and opens the Tasks
 * tab. Runs are due-only unless `force` is set, and non-cancellable; the engine refuses a tracker
 * that another process is already running.
 */
export async function runTrackers(
	trackers: TrackerToRun[],
	dbPath: string,
	opts?: RunTrackersOptions,
): Promise<void> {
	if (trackers.length === 0) return;
	if (opts?.begin && !opts.begin()) return;
	try {
		for (const tracker of trackers) {
			await createTrackerRunTask(
				tracker.trackerId,
				tracker.name,
				dbPath,
				opts?.force ?? false,
			);
		}
		openTasksTab();
	} catch (error) {
		showError("Could not run tracker", extractError(error).message);
	} finally {
		opts?.end?.();
	}
}
