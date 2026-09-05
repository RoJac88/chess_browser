import {
	extractError,
	inspectGameTransfer,
	type TransferSourceCommand,
} from "../commands";
import { showError, showInfo } from "../notify";
import { createGameTransferTaskAuto, openTasksTab } from "../stores/tasksStore";

export interface RunGameTransferTaskOptions {
	sources: TransferSourceCommand[];
	destinationKind: string;
	destinationPath: string;
	destinationPane: string | null;
	destinationName: string;
	/** Optional busy-guard: return false to skip (a transfer is already running). */
	begin?: () => boolean;
	/** Called in `finally` when `begin` returned true. */
	end?: () => void;
	/** Toast title on failure (default "Import unavailable"). */
	errorTitle?: string;
	/** Emit the "Preparing import…" notice (default true; off for silent flows). */
	notice?: boolean;
}

/**
 * Shared inspect → transfer-task → open-tasks pipeline used by every
 * drag-drop/import/export/convert flow. Resolves the sources server-side
 * (`inspectGameTransfer`) so an all-matching selection's real count drives
 * the auto-confirm threshold, then queues/starts the task and opens the
 * Tasks tab.
 */
export async function runGameTransferTask(
	opts: RunGameTransferTaskOptions,
): Promise<void> {
	if (opts.begin && !opts.begin()) return;
	try {
		if (opts.notice !== false) {
			showInfo(
				"Preparing import…",
				`${opts.sources.length} source(s) → ${opts.destinationName}`,
			);
		}
		const inspected = await inspectGameTransfer(opts.sources);
		await createGameTransferTaskAuto(
			{
				sources: opts.sources.map((source, index) => ({
					...source,
					sourceIds: inspected[index].sourceIds,
					selector: source.selector ?? null,
				})),
				destinationKind: opts.destinationKind,
				destinationPath: opts.destinationPath,
				destinationPane: opts.destinationPane,
				destinationName: opts.destinationName,
			},
			inspected.reduce((sum, item) => sum + item.count, 0),
		);
		openTasksTab();
	} catch (error) {
		showError(
			opts.errorTitle ?? "Import unavailable",
			extractError(error).message,
		);
	} finally {
		opts.end?.();
	}
}
