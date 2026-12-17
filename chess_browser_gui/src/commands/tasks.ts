import { commands as gen } from "../bindings";
import { fromResult } from "./error";
import { toTransferSourceDto } from "./mappings";
import type { MaintenanceTaskKind, Task, TransferSourceCommand } from "./types";

// ---------------------------------------------------------------------------
// Background tasks
// ---------------------------------------------------------------------------

/** Creates an import task for PGN files; it starts in awaiting-confirmation. */
export function createImportTask(
	dbPath: string,
	pgnPaths: string[],
): Promise<Task> {
	return fromResult(gen.createImportTask(dbPath, pgnPaths), { silent: true });
}

/** Creates a game-transfer task; pass autoConfirmMs to enable a countdown. */
export function createGameTransferTask(params: {
	sources: TransferSourceCommand[];
	destinationKind: string;
	destinationPath: string;
	destinationPane: string | null;
	destinationName: string;
	autoConfirmMs?: number;
}): Promise<Task> {
	return fromResult(
		gen.createGameTransferTask(
			params.sources.map(toTransferSourceDto),
			params.destinationKind,
			params.destinationPath,
			params.destinationPane,
			params.destinationName,
			params.autoConfirmMs ?? null,
		),
		{ silent: true },
	);
}

/** Creates and immediately starts (or queues) a maintenance task. */
export function createMaintenanceTask(
	kind: MaintenanceTaskKind,
	path: string,
): Promise<Task> {
	return fromResult(gen.createMaintenanceTask(kind, path), { silent: true });
}

/**
 * Queues a due-only, non-cancellable run of one tracker against one database.
 * The task starts immediately (queued behind other work on that database).
 */
export function createTrackerRunTask(
	trackerId: number,
	trackerName: string,
	dbPath: string,
	force = false,
): Promise<Task> {
	return fromResult(
		gen.createTrackerRunTask(trackerId, trackerName, dbPath, force),
		{ silent: true },
	);
}

export function listTasks(): Promise<Task[]> {
	return fromResult(gen.listTasks(), { silent: true });
}

export function startTask(id: number): Promise<Task> {
	return fromResult(gen.startTask(id), { silent: true });
}

export function cancelTask(id: number): Promise<Task> {
	return fromResult(gen.cancelTask(id), { silent: true });
}

export function removeTask(id: number): Promise<Task> {
	return fromResult(gen.removeTask(id), { silent: true });
}

export function clearFinishedTasks(): Promise<number> {
	return fromResult(gen.clearFinishedTasks(), { silent: true });
}

/** Confirms quitting despite active background tasks. */
export function requestExit(): Promise<void> {
	return fromResult(gen.requestExit(), { silent: true }).then(() => {});
}
