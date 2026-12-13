import { createEffect } from "solid-js";
import type { EngineInfo } from "../../../commands";
import {
	applyEvalPolicy,
	formatEvalTag,
	isWriteEvalPolicy,
} from "../../../lib/evaluation";
import type { GameStoreValue } from "../../../stores/gameStore";
import type { GameViewerConfigStoreValue } from "../../../stores/gameViewerConfigStore";

/** Auto-writes engine evaluations as %eval tags while the engine analyses
 * the displayed position. Owns the depth cursor (only deeper evaluations
 * overwrite), the once-per-position undo entry, and the suppression switch
 * used while the save dialog has its own tag editing open. */
export function useEvalWriter(
	gameStore: GameStoreValue,
	configStore: GameViewerConfigStoreValue,
) {
	let evalWritePositionKey: string | null = null;
	let lastEvalDepth = 0;
	let evalHistoryKey: string | null = null;
	let suppressAutoEvalWrites = false;

	const resetEvalWriteCursor = () => {
		evalWritePositionKey = null;
		lastEvalDepth = 0;
		evalHistoryKey = null;
	};

	/** Any UI flow that edits tags itself (save dialog, engine settings)
	 * sets this so the auto-writer stands down until it is done. */
	const setSuppressAutoEvalWrites = (value: boolean) => {
		suppressAutoEvalWrites = value;
	};

	createEffect(() => {
		const positionKey = `${gameStore.currentPath().join("/")}|${gameStore.currentFen()}`;
		if (positionKey === evalWritePositionKey) return;
		resetEvalWriteCursor();
		evalWritePositionKey = positionKey;
		configStore.setLatestEngineInfo(null);
	});

	function handleEngineInfo(info: EngineInfo | null) {
		configStore.setLatestEngineInfo(info);
		if (!info) return;
		if (!info.fen || info.fen !== gameStore.currentFen()) return;

		const positionKey = `${gameStore.currentPath().join("/")}|${info.fen}`;
		if (positionKey !== evalWritePositionKey) {
			resetEvalWriteCursor();
			evalWritePositionKey = positionKey;
		}
		if (!info.maxDepthReached) {
			lastEvalDepth = 0;
			evalHistoryKey = null;
			return;
		}

		const depth = Math.max(1, info.depth);
		if (depth <= lastEvalDepth) return;
		const policy = configStore.writeEvalPolicy();
		if (!isWriteEvalPolicy(policy)) return;
		const value = formatEvalTag(info.lines[0], depth);
		if (value == null) return;

		const data = gameStore.gameData();
		// Read-only while an engine analysis runs: it writes the evals itself.
		if (!data || suppressAutoEvalWrites || gameStore.locked()) return;
		const path = gameStore.currentPath();
		// The path may be stale (e.g. an engine tick racing a game switch);
		// skip the write instead of throwing on a missing node.
		const currentTags =
			path.length === 0
				? data.initial_tags
				: gameStore.getNodeAt(data.tree, path)?.tags;
		if (currentTags === undefined) return;
		lastEvalDepth = depth;
		const result = applyEvalPolicy(
			currentTags,
			value,
			depth,
			Math.max(1, configStore.maxDepth()),
			policy,
		);
		if (!result.changed) return;

		if (evalHistoryKey !== positionKey) {
			gameStore.pushHistory();
			evalHistoryKey = positionKey;
		}
		gameStore.setGameData((prev) => {
			if (!prev) return prev;
			const next = structuredClone(prev);
			if (path.length === 0) {
				next.initial_tags = result.tags;
			} else {
				const target = gameStore.getNodeAt(next.tree, path);
				if (!target) return prev;
				target.tags = result.tags;
			}
			return next;
		});
	}

	/** Re-applies the most recent engine info (e.g. after a policy change)
	 * without storing new info. */
	const replayEngineInfo = () => {
		const info = configStore.latestEngineInfo();
		if (info) handleEngineInfo(info);
	};

	return {
		handleEngineInfo,
		resetEvalWriteCursor,
		setSuppressAutoEvalWrites,
		replayEngineInfo,
	};
}

export type EvalWriter = ReturnType<typeof useEvalWriter>;
