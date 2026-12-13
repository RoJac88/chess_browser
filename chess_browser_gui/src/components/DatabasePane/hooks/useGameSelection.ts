import { createEffect, createSignal, onCleanup } from "solid-js";
import type { GameFilter, OpenDatabase } from "../../../commands";
import {
	type GameSelector,
	type SelectionStats,
	selectionStats,
} from "../../../commands";
import { useSelectionState } from "../../../lib/composables";

/** All-matching selection: the filter captured when select-all was pressed.
 * While active, `selection` holds *exclusions* until the mode is left. */
export interface AllMatchingSelection {
	filterSnapshot: GameFilter;
	snapshotTotal: number;
}

/** Game-table selection, including the backend-resolved "all matching"
 * mode, plus the debounced delete/restore stats for the toolbar. */
export function useGameSelection(props: { database: OpenDatabase }) {
	const { selection, lastClickedIndex, handleSelectionChange, clearSelection } =
		useSelectionState();
	const [allMatching, setAllMatching] =
		createSignal<AllMatchingSelection | null>(null);
	const [stats, setStats] = createSignal<SelectionStats | null>(null);

	/** Drops both the explicit selection and the all-matching mode. */
	const resetSelection = () => {
		setAllMatching(null);
		clearSelection();
	};

	/** The selection as a backend selector, or null when nothing is selected. */
	const currentSelector = (): GameSelector | null => {
		const all = allMatching();
		if (all) {
			return {
				kind: "allMatching",
				filter: all.filterSnapshot,
				excludeIds: [...selection()],
			};
		}
		if (selection().size === 0) return null;
		return { kind: "ids", ids: [...selection()] };
	};

	const selectedCount = () => {
		const all = allMatching();
		if (all) return Math.max(all.snapshotTotal - selection().size, 0);
		return selection().size;
	};

	let statsGeneration = 0;
	createEffect(() => {
		const sel = currentSelector();
		if (!sel) {
			statsGeneration++;
			setStats(null);
			return;
		}
		const gen = ++statsGeneration;
		const timer = setTimeout(() => {
			selectionStats(props.database.path, sel)
				.then((s) => {
					if (gen === statsGeneration) setStats(s);
				})
				.catch(() => {});
		}, 120);
		onCleanup(() => clearTimeout(timer));
	});

	/** True when every selected game is already soft-deleted, so the
	 * toolbar's delete button acts as Restore. PGN has no soft delete. */
	const restoreMode = () => {
		if (props.database.kind === "pgn") return false;
		const s = stats();
		return !!s && s.total > 0 && s.deletable === 0 && s.restorable > 0;
	};

	/** Selection ids, resolving all-matching mode through `resolveAll`. */
	const selectedIds = async (
		resolveAll: (selector: GameSelector) => Promise<number[]>,
	): Promise<number[]> => {
		const all = allMatching();
		if (!all) return [...selection()];
		return resolveAll({
			kind: "allMatching",
			filter: all.filterSnapshot,
			excludeIds: [...selection()],
		});
	};

	return {
		selection,
		lastClickedIndex,
		handleSelectionChange,
		clearSelection,
		allMatching,
		setAllMatching,
		resetSelection,
		currentSelector,
		selectedCount,
		restoreMode,
		selectedIds,
	};
}
