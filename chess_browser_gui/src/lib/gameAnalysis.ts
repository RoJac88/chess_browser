import type { GameTreeNode, Task } from "../commands";
import { isActiveStatus } from "../stores/tasksStore";

/** Task kind of engine game analyses (mirrors the backend constant). */
export const ANALYSIS_TASK_KIND = "engine-analysis";

/** Identifies the game a viewer shows, for matching analysis tasks. */
export interface AnalysisViewKey {
	/** This window's label (window-buffer analyses). */
	label: string | null;
	/** Stored source of the shown game; null for clipboard/unsaved games. */
	dbPath: string | null;
	gameId: number | null;
}

/**
 * The non-terminal analysis task that makes this viewer read-only: one
 * analysing this window's buffer, or a database-pane batch that includes
 * the shown game. `delivered` holds tasks whose result this viewer already
 * received (a batch stays active after finishing our game).
 */
export function activeAnalysisFor(
	tasks: readonly Task[],
	key: AnalysisViewKey,
	delivered: ReadonlySet<number>,
): Task | null {
	for (const task of tasks) {
		if (task.kind !== ANALYSIS_TASK_KIND || !isActiveStatus(task.status))
			continue;
		if (delivered.has(task.id)) continue;
		const payload = task.payload;
		if (payload?.type !== "gameAnalysis") continue;
		if (key.label !== null && payload.windowLabel === key.label) return task;
		if (
			key.dbPath !== null &&
			key.gameId !== null &&
			payload.dbPath === key.dbPath &&
			payload.gameIds.includes(key.gameId)
		)
			return task;
	}
	return null;
}

/** UCI moves of the tree's mainline (first child at every node). */
export function mainlineUcis(tree: GameTreeNode): string[] {
	const moves: string[] = [];
	let node = tree.children[0];
	while (node) {
		moves.push(node.uci);
		node = node.children[0];
	}
	return moves;
}

/** Progress percentage of a task, or null while indeterminate. */
export function taskPercent(task: Task): number | null {
	const progress = task.progress;
	if (!progress || progress.total == null || progress.total <= 0) return null;
	return Math.min(100, Math.round((progress.current / progress.total) * 100));
}
