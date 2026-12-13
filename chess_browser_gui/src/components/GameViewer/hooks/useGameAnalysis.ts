import { batch, createEffect, createMemo, createSignal } from "solid-js";
import { useAction } from "../../../actions";
import { events } from "../../../bindings";
import type {
	DbKind,
	GameAnalysis,
	GameAnalysisReady,
} from "../../../commands";
import {
	applyGameAnalysisToBuffer,
	createGameAnalysisTask,
	extractError,
	treeToAnnotations,
} from "../../../commands";
import { useTauriEvent } from "../../../lib/composables";
import {
	type AnalysisViewKey,
	activeAnalysisFor,
	mainlineUcis,
} from "../../../lib/gameAnalysis";
import { showError, showSuccess } from "../../../notify";
import type { GameStoreValue } from "../../../stores/gameStore";
import type { GameViewerConfigStoreValue } from "../../../stores/gameViewerConfigStore";
import { useTasks } from "../../../stores/tasksStore";

/** `White 92% (1 mistake) · Black 78% (2 blunders)` */
export function describeAnalysis(analysis: GameAnalysis): string {
	const side = (name: string, s: GameAnalysis["white"]) => {
		const parts: string[] = [];
		const push = (n: number, one: string, many: string) => {
			if (n > 0) parts.push(`${n} ${n === 1 ? one : many}`);
		};
		push(s.blunders, "blunder", "blunders");
		push(s.mistakes, "mistake", "mistakes");
		push(s.inaccuracies, "inaccuracy", "inaccuracies");
		const errors = parts.length > 0 ? parts.join(", ") : "no errors";
		return s.accuracy != null
			? `${name} ${Math.round(s.accuracy)}% (${errors})`
			: `${name} (${errors})`;
	};
	return `${side("White", analysis.white)} · ${side("Black", analysis.black)}`;
}

/**
 * Engine analysis of the shown game, run as a background task.
 *
 * The viewer is read-only (`gameStore.locked`) while an analysis targets
 * it: either one it requested for its own buffer, or a database-pane batch
 * that includes the shown stored game. When the finished analysis arrives
 * it is merged into the *current* buffer as one undoable edit; for a
 * database batch on a clean buffer the result is already saved, so the
 * viewer stays clean.
 */
export function useGameAnalysis(
	props: {
		dbPath: string;
		gameId?: number;
		format?: DbKind | "clipboard";
		mode?: "view" | "new";
	},
	gameStore: GameStoreValue,
	configStore: GameViewerConfigStoreValue,
	options: {
		windowLabel: () => string | null;
		shortcutsAllowed: () => boolean;
	},
) {
	const tasks = useTasks();
	const [requesting, setRequesting] = createSignal(false);
	const [applying, setApplying] = createSignal(false);
	/** Tasks whose result this viewer already merged. */
	const [delivered, setDelivered] = createSignal<ReadonlySet<number>>(
		new Set(),
	);

	const viewKey = (): AnalysisViewKey => {
		const storedId =
			props.mode === "new" ? gameStore.createdId() : (props.gameId ?? null);
		const stored =
			props.format !== "clipboard" &&
			props.format !== "chessbase" &&
			storedId !== null;
		return {
			label: options.windowLabel(),
			dbPath: stored ? props.dbPath : null,
			gameId: stored ? storedId : null,
		};
	};

	const activeTask = createMemo(() =>
		activeAnalysisFor(tasks.tasks(), viewKey(), delivered()),
	);
	const busy = () => activeTask() !== null || requesting() || applying();

	createEffect(() => gameStore.setLocked(busy()));

	async function requestAnalysis() {
		if (busy()) return;
		const data = gameStore.gameData();
		const label = options.windowLabel();
		if (!data || !label) return;
		const engine = configStore.selectedEngine();
		if (!engine) {
			showError(
				"No engine configured",
				"Add a UCI engine in Settings → Engines to analyze games.",
			);
			return;
		}
		const moves = mainlineUcis(data.tree);
		if (moves.length === 0) {
			showError("Nothing to analyze", "The game has no moves yet.");
			return;
		}
		const key = viewKey();
		setRequesting(true);
		try {
			const task = await createGameAnalysisTask(
				engine,
				configStore.maxDepth(),
				{
					kind: "window",
					label,
					title: `${data.tags.white || "?"} – ${data.tags.black || "?"}`,
					initialFen: data.initial_fen,
					moves,
					dbPath: key.dbPath,
					gameId: key.gameId,
				},
			);
			tasks.upsert(task);
		} catch (e) {
			showError("Could not start the analysis", extractError(e).message);
		} finally {
			setRequesting(false);
		}
	}

	function cancelAnalysis() {
		const task = activeTask();
		if (task) void tasks.cancel(task.id);
	}

	function isForThisViewer(ready: GameAnalysisReady): boolean {
		const key = viewKey();
		if (ready.windowLabel !== null) return ready.windowLabel === key.label;
		return (
			ready.dbPath !== null &&
			ready.dbPath === key.dbPath &&
			ready.gameId === key.gameId
		);
	}

	async function receive(ready: GameAnalysisReady) {
		if (!isForThisViewer(ready)) return;
		const data = gameStore.gameData();
		if (!data) return;
		setApplying(true);
		try {
			const wasClean = !gameStore.isDirty();
			const buffer = treeToAnnotations(
				data.initial_comment,
				data.initial_tags,
				data.tree,
			);
			const view = await applyGameAnalysisToBuffer({
				initialFen: data.initial_fen,
				initialComment: buffer.initial_comment,
				initialTags: buffer.initial_tags,
				annotations: buffer.moves,
				analysis: ready.analysis,
			});
			// The viewer switched games meanwhile: the result is not ours.
			if (gameStore.gameData() !== data) return;
			const next = {
				...data,
				tree: view.tree,
				initial_comment: view.initial_comment,
				initial_tags: view.initial_tags,
				has_eval_tags: view.has_eval_tags,
			};
			batch(() => {
				gameStore.pushHistory();
				gameStore.setGameData(next);
				// A database batch saved exactly this merge already.
				if (ready.saved && wasClean)
					gameStore.setSavedSnapshot(gameStore.editableGameSnapshot(next));
			});
			showSuccess("Analysis complete", describeAnalysis(ready.analysis));
		} catch (e) {
			showError("Could not apply the analysis", extractError(e).message);
		} finally {
			setDelivered((prev) => new Set(prev).add(ready.taskId));
			setApplying(false);
		}
	}

	useTauriEvent(events.gameAnalysisReady, (ready) => void receive(ready));

	useAction({
		id: "game.analyze",
		when: () => options.shortcutsAllowed() && !busy(),
		run: () => void requestAnalysis(),
	});
	useAction({ id: "game.cancel-analysis", run: cancelAnalysis });

	return {
		/** The analysis task holding this viewer read-only, if any. */
		activeTask,
		/** True while the viewer is read-only because of an analysis. */
		busy,
		applying,
		requestAnalysis,
		cancelAnalysis,
	};
}

export type GameAnalysisControls = ReturnType<typeof useGameAnalysis>;
