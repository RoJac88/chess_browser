import { type Accessor, createEffect, createSignal, onCleanup } from "solid-js";
import type { Config, GameRecord } from "../commands";
import {
	loadColumnOrder,
	loadColumnWidths,
	loadDefaultSortColumn,
	loadDefaultSortDirection,
	saveColumnOrder,
	saveColumnWidths,
	saveDefaultSortColumn,
	saveDefaultSortDirection,
} from "../utils";

/** Structural shape of a generated tauri-specta event handle (bindings.ts). */
interface TauriSpectaEvent<T> {
	listen: (cb: (event: { payload: T }) => void) => Promise<() => void>;
}

/** Subscribes to a typed backend event for the lifetime of the scope. */
export function useTauriEvent<T>(
	event: TauriSpectaEvent<T>,
	handler: (payload: T) => void,
): void {
	createEffect(() => {
		let unlisten: (() => void) | undefined;
		event
			.listen((e) => handler(e.payload))
			.then((fn) => {
				unlisten = fn;
			});
		onCleanup(() => unlisten?.());
	});
}

const SORTABLE_COLUMNS: readonly (keyof GameRecord)[] = [
	"id",
	"white",
	"black",
	"white_elo",
	"black_elo",
	"event",
	"date",
	"result",
	"moves",
	"site",
	"round",
];

export function usePersistedSort() {
	const savedCol = loadDefaultSortColumn() as keyof GameRecord | null;
	const savedDir = loadDefaultSortDirection();
	const [sortState, setSortState] = createSignal<SortState>({
		column: savedCol && SORTABLE_COLUMNS.includes(savedCol) ? savedCol : "date",
		direction: savedDir ?? "desc",
	});

	const handleSortChange = (column: keyof GameRecord) => {
		setSortState((prev) => {
			if (prev.column === column) {
				return { column, direction: prev.direction === "asc" ? "desc" : "asc" };
			}
			return { column, direction: "asc" };
		});
	};

	createEffect(() => {
		const s = sortState();
		saveDefaultSortColumn(s.column);
		saveDefaultSortDirection(s.direction);
	});

	return { sortState, handleSortChange };
}

export function useSelectionState() {
	const [selection, setSelection] = createSignal<Set<number>>(new Set());
	const [lastClickedIndex, setLastClickedIndex] = createSignal<number | null>(
		null,
	);

	const handleSelectionChange = (
		keys: Set<number>,
		lastClicked: number | null,
	) => {
		setSelection(keys);
		setLastClickedIndex(lastClicked);
	};

	const clearSelection = () => {
		setSelection(new Set<number>());
		setLastClickedIndex(null);
	};

	return {
		selection,
		setSelection,
		lastClickedIndex,
		handleSelectionChange,
		clearSelection,
	};
}

export function useColumnWidths() {
	const [columnWidths, setColumnWidths] = createSignal<Record<string, number>>(
		loadColumnWidths(),
	);

	const handleColumnResize = (key: string, width: number) => {
		setColumnWidths((prev) => {
			const next = { ...prev, [key]: width };
			saveColumnWidths(next);
			return next;
		});
	};

	return { columnWidths, handleColumnResize };
}

/** Persisted drag-reorder state for table columns (shared storage key). */
export function useColumnOrder() {
	const [columnOrder, setColumnOrder] = createSignal<string[] | null>(
		loadColumnOrder(),
	);

	const handleColumnReorder = (newOrder: string[]) => {
		setColumnOrder(newOrder);
		saveColumnOrder(newOrder);
	};

	return { columnOrder, handleColumnReorder };
}

/** Orders `columns` by the saved drag order: known keys first (in saved
 * order), then any columns added since the order was persisted. */
export function applyColumnOrder<T extends { key: string }>(
	columns: T[],
	order: string[] | null,
): T[] {
	if (!order) return columns;
	const orderSet = new Set(order);
	const sorted = columns
		.filter((c) => orderSet.has(c.key))
		.sort((a, b) => order.indexOf(a.key) - order.indexOf(b.key));
	const remaining = columns.filter((c) => !orderSet.has(c.key));
	return [...sorted, ...remaining];
}

/** Column visibility/width overrides derived from the config store — no
 * extra config-file read, and `columns` patches propagate live. */
export function useColumnDefaults(config: Accessor<Config | null>) {
	const columnDefaults = () => config()?.columns ?? [];
	return { columnDefaults };
}
export interface SortState<TColumn extends string = keyof GameRecord> {
	column: TColumn;
	direction: "asc" | "desc";
}
