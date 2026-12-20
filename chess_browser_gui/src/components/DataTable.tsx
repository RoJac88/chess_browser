import { Button } from "@kobalte/core/button";
import { createVirtualizer } from "@tanstack/solid-virtual";
import type { JSX } from "solid-js";
import {
	createEffect,
	createMemo,
	createSignal,
	createUniqueId,
	For,
} from "solid-js";
import { type SelectionContext, useAction, useDispatch } from "../actions";
import type { SortState } from "../lib/composables";
import { EmptyState } from "./ui/EmptyState";
import "./DataTable.css";

export const ROW_HEIGHT = 28;
const OVERSCAN = 8;
const MIN_COL_WIDTH = 40;
const MAX_COL_WIDTH = 600;
// WebViews cap an element's scrollable height near 2^24 pixels.
const MAX_PHYSICAL_SCROLL_HEIGHT = 16_000_000;

export interface DataTableColumn<T> {
	key: string;
	label: string;
	width?: number;
	align?: "left" | "right";
	sortable?: boolean;
	render?: (row: T) => string;
}

interface DataTableProps<T, K extends string | number> {
	rows: T[];
	rowCount?: number;
	getRowAt?: (index: number) => T | undefined;
	getKey: (row: T, index: number) => K;
	columns: DataTableColumn<T>[];
	multiSelect?: boolean;
	selectedKeys: ReadonlySet<K>;
	/**
	 * Extra gate for every keyboard action, combined with table focus.
	 * Lets hosts (e.g. the game-viewer Games tab) suspend list keys while
	 * a modal owns the keyboard.
	 */
	actionsEnabled?: () => boolean;
	/**
	 * Keys rendered with the open/active indicator (same accent treatment
	 * as the file explorer's active rows). Independent from selection.
	 */
	activeKeys?: ReadonlySet<K>;
	/**
	 * When true the selection is inverted: every row is considered selected
	 * except the keys in `selectedKeys` (exclusions). Used for huge
	 * "select all matching" selections resolved on the backend.
	 */
	selectAllActive?: boolean;
	lastClickedIndex?: number | null;
	onSelectionChange: (keys: Set<K>, lastClickedIndex: number | null) => void;
	/** Invoked for ctrl+click while `selectAllActive` toggles an exclusion. */
	onToggleExclude?: (key: K) => void;
	onSelectAll?: () => void;
	onActivate: (key: K) => void;
	sortState?: SortState<string>;
	onSortChange?: (key: string) => void;
	onColumnResize?: (key: string, width: number) => void;
	onColumnReorder?: (newOrder: string[]) => void;
	emptyMessage?: string;
	/** Accessible name of the grid ("Games", "players"). */
	ariaLabel?: string;
	footer?: JSX.Element;
	getCellClass?: (row: T, column: DataTableColumn<T>) => string;
	getRowClass?: (row: T) => string;
	onDeleteKey?: () => void;
	onCopyKey?: () => void;
	onPasteKey?: () => void;
	/**
	 * Right-click on a row. A row outside the selection becomes the whole
	 * selection first, so the menu acts on what was clicked.
	 */
	onRowContextMenu?: (key: K, index: number, e: MouseEvent) => void;
	onDragStart?: (row: T, key: K, e: DragEvent) => void;
	onDragOver?: (e: DragEvent) => void;
	onDrop?: (e: DragEvent) => void;
}

function columnStyle<T>(col: DataTableColumn<T>): Record<string, string> {
	const w = `${col.width ?? 100}px`;
	return { width: w, "min-width": w, "max-width": w };
}

export function DataTable<T, K extends string | number>(
	props: DataTableProps<T, K>,
) {
	let containerRef: HTMLDivElement | undefined;
	// Ids for grid semantics: the focusable scroll area is the grid, adopts
	// the header row via aria-owns and points aria-activedescendant at the
	// keyboard cursor row so row changes are announced.
	const gridId = createUniqueId();
	const headerRowId = `${gridId}-header`;
	const rowId = (index: number) => `${gridId}-row-${index}`;
	const isRowSelected = (key: K) =>
		props.selectAllActive
			? !props.selectedKeys.has(key)
			: props.selectedKeys.has(key);
	const activeDescendant = () => {
		const index = props.lastClickedIndex;
		return index != null && index < count() ? rowId(index) : undefined;
	};

	const [scrollTick, setScrollTick] = createSignal(0);
	const [draggingColKey, setDraggingColKey] = createSignal<string | null>(null);
	const [dragOverColKey, setDragOverColKey] = createSignal<string | null>(null);
	const [lastExtendIndex, setLastExtendIndex] = createSignal<number | null>(
		null,
	);
	// Deferred navigation waiting for an unloaded page to arrive.
	const [pendingNav, setPendingNav] = createSignal<
		| { mode: "select"; index: number }
		| { mode: "extend"; index: number }
		| { mode: "range"; from: number; to: number }
		| null
	>(null);

	const count = () => props.rowCount ?? props.rows.length;
	const physicalCount = () =>
		Math.min(
			count(),
			Math.max(1, Math.floor(MAX_PHYSICAL_SCROLL_HEIGHT / ROW_HEIGHT)),
		);
	const compressedScroll = () => physicalCount() < count();
	const toPhysicalIndex = (index: number) => {
		if (!compressedScroll()) return index;
		return Math.round(
			(index * (physicalCount() - 1)) / Math.max(1, count() - 1),
		);
	};
	const toLogicalIndex = (index: number) => {
		if (!compressedScroll()) return index;
		return Math.min(
			count() - 1,
			Math.round((index * (count() - 1)) / Math.max(1, physicalCount() - 1)),
		);
	};

	/** Returns the key at `index`, or undefined while the row is unloaded. */
	const keyAt = (index: number): K | undefined => {
		if (index < 0 || index >= count()) return undefined;
		const data = props.getRowAt?.(index) ?? props.rows[index];
		return data == null ? undefined : props.getKey(data, index);
	};

	const selectIndexDeferred = (index: number) => {
		const key = keyAt(index);
		if (key !== undefined) {
			props.onSelectionChange(new Set<K>([key]), index);
			return;
		}
		setPendingNav({ mode: "select", index });
	};

	const selectRangeDeferred = (from: number, to: number) => {
		const keys = new Set<K>();
		for (let i = from; i <= to; i++) {
			const key = keyAt(i);
			if (key === undefined) {
				setPendingNav({ mode: "range", from, to });
				return;
			}
			keys.add(key);
		}
		props.onSelectionChange(keys, props.lastClickedIndex ?? null);
	};

	const virtualizer = createVirtualizer({
		get count() {
			return physicalCount();
		},
		getScrollElement: () => containerRef ?? null,
		estimateSize: () => ROW_HEIGHT,
		overscan: OVERSCAN,
		onChange: () => setScrollTick((t) => t + 1),
	});

	const visibleRows = createMemo(() => {
		props.rows;
		scrollTick();
		return virtualizer
			.getVirtualItems()
			.filter((item) => item.index >= 0 && item.index < physicalCount())
			.map((item) => ({
				item,
				index: toLogicalIndex(item.index),
				data:
					props.getRowAt?.(toLogicalIndex(item.index)) ??
					props.rows[toLogicalIndex(item.index)],
			}));
	});

	const headerCols = createMemo(() => {
		const sort = props.sortState;
		return props.columns.map((c) => ({
			col: c,
			isSorted: sort != null && sort.column === c.key,
			indicator:
				sort != null && sort.column === c.key
					? sort.direction === "asc"
						? " ▲"
						: " ▼"
					: "",
		}));
	});

	// Completes navigation/range requests once the target pages finish
	// loading. Re-runs whenever the row source changes because `keyAt`
	// reads through `getRowAt`, which tracks the page cache.
	createEffect(() => {
		const pending = pendingNav();
		if (!pending) return;
		if (pending.mode === "select") {
			const key = keyAt(pending.index);
			if (key !== undefined) {
				setPendingNav(null);
				props.onSelectionChange(new Set<K>([key]), pending.index);
			}
			return;
		}
		if (pending.mode === "extend") {
			const key = keyAt(pending.index);
			if (key !== undefined) {
				setPendingNav(null);
				const keys = new Set<K>(props.selectedKeys);
				keys.add(key);
				setLastExtendIndex(pending.index);
				props.onSelectionChange(keys, props.lastClickedIndex ?? null);
			}
			return;
		}
		const keys = new Set<K>();
		for (let i = pending.from; i <= pending.to; i++) {
			const key = keyAt(i);
			if (key === undefined) return;
			keys.add(key);
		}
		setPendingNav(null);
		props.onSelectionChange(keys, props.lastClickedIndex ?? null);
	});

	createEffect(() => {
		const idx = props.lastClickedIndex;
		if (
			idx != null &&
			idx >= 0 &&
			idx < (props.rowCount ?? props.rows.length)
		) {
			virtualizer.scrollToIndex(toPhysicalIndex(idx), { align: "auto" });
		}
	});

	createEffect(() => {
		const idx = lastExtendIndex();
		if (
			idx != null &&
			idx >= 0 &&
			idx < (props.rowCount ?? props.rows.length)
		) {
			virtualizer.scrollToIndex(toPhysicalIndex(idx), { align: "auto" });
		}
	});

	const dispatch = useDispatch();

	const handleRowClick = (key: K, index: number, event: MouseEvent) => {
		if (
			!props.multiSelect ||
			(!event.shiftKey && !event.ctrlKey && !event.metaKey)
		) {
			dispatch(
				"table.select-row",
				{ key, index, shiftKey: false, ctrlKey: false, metaKey: false },
				event,
			);
			return;
		}
		if (event.shiftKey && props.lastClickedIndex != null) {
			dispatch(
				"table.range-select",
				{
					key,
					index,
					shiftKey: true,
					ctrlKey: event.ctrlKey,
					metaKey: event.metaKey,
				},
				event,
			);
		} else if (event.ctrlKey || event.metaKey) {
			dispatch(
				"table.toggle-select",
				{
					key,
					index,
					shiftKey: false,
					ctrlKey: event.ctrlKey,
					metaKey: event.metaKey,
				},
				event,
			);
		} else {
			dispatch(
				"table.select-row",
				{ key, index, shiftKey: false, ctrlKey: false, metaKey: false },
				event,
			);
		}
	};

	const moveSelection = (direction: "down" | "up", extend = false) => {
		if (count() === 0) return;
		if (!extend) {
			const from = props.lastClickedIndex;
			let next: number;
			if (from == null || from < 0) {
				next = direction === "down" ? 0 : count() - 1;
			} else {
				next =
					direction === "down"
						? Math.min(from + 1, count() - 1)
						: Math.max(from - 1, 0);
			}
			selectIndexDeferred(next);
			return;
		}
		const anchor = props.lastClickedIndex;
		const tip = lastExtendIndex();
		let from: number;
		if (tip != null) {
			from = tip;
		} else if (anchor != null && anchor >= 0) {
			from = anchor;
		} else {
			const next = direction === "down" ? 0 : count() - 1;
			selectIndexDeferred(next);
			setLastExtendIndex(next);
			return;
		}
		const next =
			direction === "down"
				? Math.min(from + 1, count() - 1)
				: Math.max(from - 1, 0);
		if (next === from) return;
		const nextKey = keyAt(next);
		if (nextKey === undefined) {
			// Target page not loaded yet: scroll there and retry after load.
			setLastExtendIndex(next);
			virtualizer.scrollToIndex(toPhysicalIndex(next), { align: "auto" });
			setPendingNav({ mode: "extend", index: next });
			return;
		}
		const keys = new Set<K>(props.selectedKeys);
		if (keys.has(nextKey)) {
			keys.delete(nextKey);
			setLastExtendIndex(next === anchor ? null : next);
		} else {
			keys.add(nextKey);
			setLastExtendIndex(next);
		}
		props.onSelectionChange(keys, props.lastClickedIndex ?? null);
	};

	const tableOwnsFocus = (e: KeyboardEvent | Event) =>
		(e.target as HTMLElement | null)?.closest(".data-table__scroll") ===
		containerRef;
	const actionsAllowed = (e: KeyboardEvent | Event) =>
		tableOwnsFocus(e) && (props.actionsEnabled?.() ?? true);
	const activate = (ctx?: unknown) => {
		if (ctx !== undefined) {
			props.onActivate(ctx as K);
			return;
		}
		const first = props.selectedKeys.values().next().value;
		if (first !== undefined) props.onActivate(first);
	};
	const selectAll = () => props.onSelectAll?.();
	const selectBoundary = (index: number, extend: boolean) => {
		if (count() === 0) return;
		if (!extend || props.lastClickedIndex == null) {
			setLastExtendIndex(null);
			selectIndexDeferred(index);
			return;
		}
		setLastExtendIndex(null);
		const from = Math.min(props.lastClickedIndex, index);
		const to = Math.max(props.lastClickedIndex, index);
		selectRangeDeferred(from, to);
	};
	const page = (direction: "up" | "down") => {
		containerRef?.scrollBy({
			top:
				direction === "down"
					? containerRef.clientHeight
					: -containerRef.clientHeight,
		});
	};

	useAction({
		id: "table.select-row",
		when: actionsAllowed,
		run: (ctx) => {
			const c = ctx as SelectionContext;
			setLastExtendIndex(null);
			props.onSelectionChange(new Set<K>([c.key as K]), c.index);
		},
	});
	useAction({
		id: "table.range-select",
		when: actionsAllowed,
		run: (ctx) => {
			const c = ctx as SelectionContext;
			setLastExtendIndex(null);
			const from = Math.min(props.lastClickedIndex!, c.index);
			const to = Math.max(props.lastClickedIndex!, c.index);
			selectRangeDeferred(from, to);
		},
	});
	useAction({
		id: "table.toggle-select",
		when: actionsAllowed,
		run: (ctx) => {
			const c = ctx as SelectionContext;
			setLastExtendIndex(null);
			if (props.selectAllActive && props.onToggleExclude) {
				props.onToggleExclude(c.key as K);
				return;
			}
			const next = new Set<K>(props.selectedKeys);
			if (next.has(c.key as K)) next.delete(c.key as K);
			else next.add(c.key as K);
			props.onSelectionChange(next, c.index);
		},
	});
	useAction({
		id: "table.select-next",
		when: actionsAllowed,
		run: () => moveSelection("down"),
	});
	useAction({
		id: "table.select-previous",
		when: actionsAllowed,
		run: () => moveSelection("up"),
	});
	useAction({
		id: "table.select-first",
		when: actionsAllowed,
		run: () => selectBoundary(0, false),
	});
	useAction({
		id: "table.select-last",
		when: actionsAllowed,
		run: () => selectBoundary(count() - 1, false),
	});
	useAction({
		id: "table.extend-selection-down",
		when: actionsAllowed,
		run: () => moveSelection("down", true),
	});
	useAction({
		id: "table.extend-selection-up",
		when: actionsAllowed,
		run: () => moveSelection("up", true),
	});
	useAction({
		id: "table.extend-selection-first",
		when: actionsAllowed,
		run: () => selectBoundary(0, true),
	});
	useAction({
		id: "table.extend-selection-last",
		when: actionsAllowed,
		run: () => selectBoundary(count() - 1, true),
	});
	useAction({
		id: "table.page-up",
		when: actionsAllowed,
		run: () => page("up"),
	});
	useAction({
		id: "table.page-down",
		when: actionsAllowed,
		run: () => page("down"),
	});
	useAction({
		id: "table.activate",
		when: (e) => actionsAllowed(e) && props.selectedKeys.size > 0,
		run: activate,
	});
	useAction({
		id: "table.clear-selection",
		when: actionsAllowed,
		run: () => {
			setLastExtendIndex(null);
			props.onSelectionChange(new Set<K>(), null);
		},
	});
	useAction({
		id: "table.select-all",
		when: (e) => actionsAllowed(e) && !!props.multiSelect,
		run: selectAll,
	});
	useAction({
		id: "table.copy",
		when: actionsAllowed,
		run: () => props.onCopyKey?.(),
	});
	useAction({
		id: "table.paste",
		when: actionsAllowed,
		run: () => props.onPasteKey?.(),
	});
	useAction({
		id: "table.delete",
		when: (e) => actionsAllowed(e) && props.selectedKeys.size > 0,
		run: () => props.onDeleteKey?.(),
	});

	const handleRowContextMenu = (key: K, index: number, e: MouseEvent) => {
		if (!props.onRowContextMenu) return;
		e.preventDefault();
		containerRef?.focus();
		if (!isRowSelected(key)) {
			setLastExtendIndex(null);
			props.onSelectionChange(new Set<K>([key]), index);
		}
		props.onRowContextMenu(key, index, e);
	};

	const handleContainerClick = (e: MouseEvent) => {
		const target = e.target as HTMLElement;
		if (
			target === containerRef ||
			target.classList.contains("data-table__spacer")
		) {
			dispatch("table.clear-selection", undefined, e);
		}
	};

	const startColumnResize = (e: PointerEvent, col: DataTableColumn<T>) => {
		if (!props.onColumnResize) return;
		e.preventDefault();
		e.stopPropagation();
		const startX = e.clientX;
		const startWidth = col.width ?? 100;
		const onMove = (ev: PointerEvent) => {
			const dx = ev.clientX - startX;
			const width = Math.max(
				MIN_COL_WIDTH,
				Math.min(MAX_COL_WIDTH, startWidth + dx),
			);
			props.onColumnResize?.(col.key, Math.round(width));
		};
		const onUp = () => {
			window.removeEventListener("pointermove", onMove);
			window.removeEventListener("pointerup", onUp);
			document.body.style.cursor = "";
		};
		window.addEventListener("pointermove", onMove);
		window.addEventListener("pointerup", onUp);
		document.body.style.cursor = "col-resize";
	};

	const handleColDragStart = (key: string, e: DragEvent) => {
		if (!e.dataTransfer) return;
		e.dataTransfer.effectAllowed = "move";
		e.dataTransfer.setData("text/x-column-key", key);
		setDraggingColKey(key);
	};

	const handleColDragOver = (key: string, e: DragEvent) => {
		if (!props.onColumnReorder) return;
		const src = draggingColKey();
		if (!src || src === key) return;
		e.preventDefault();
		e.dataTransfer!.dropEffect = "move";
		setDragOverColKey(key);
	};

	const handleColDrop = (targetKey: string, e: DragEvent) => {
		if (!props.onColumnReorder) return;
		const srcKey =
			draggingColKey() ?? e.dataTransfer?.getData("text/x-column-key");
		if (!srcKey || srcKey === targetKey) return;
		e.preventDefault();
		const currentOrder = props.columns.map((c) => c.key);
		const srcIdx = currentOrder.indexOf(srcKey);
		const tgtIdx = currentOrder.indexOf(targetKey);
		if (srcIdx < 0 || tgtIdx < 0) return;
		const next = [...currentOrder];
		next.splice(srcIdx, 1);
		next.splice(tgtIdx, 0, srcKey);
		setDraggingColKey(null);
		setDragOverColKey(null);
		props.onColumnReorder(next);
	};

	const handleColDragEnd = () => {
		setDraggingColKey(null);
		setDragOverColKey(null);
	};

	return (
		<div class="data-table">
			{/* biome-ignore lint/a11y/useFocusableInteractive: focus stays on the grid (aria-activedescendant); focusable rows would drop focus when virtualized rows unmount */}
			{/* biome-ignore lint/a11y/useSemanticElements: virtualized grid with absolutely positioned rows; native table layout cannot host it */}
			<div class="data-table__header" id={headerRowId} role="row">
				<For each={headerCols()}>
					{(h) => (
						// biome-ignore lint/a11y/useFocusableInteractive: focus stays on the grid (aria-activedescendant); focusable rows would drop focus when virtualized rows unmount
						// biome-ignore lint/a11y/useSemanticElements: header cell of the virtualized ARIA grid (see header row)
						<div
							role="columnheader"
							aria-sort={
								h.isSorted
									? props.sortState?.direction === "asc"
										? "ascending"
										: "descending"
									: undefined
							}
							class="data-table__header-cell"
							classList={{
								"data-table__header-cell--right": h.col.align === "right",
								"data-table__header-cell--dragging":
									draggingColKey() === h.col.key,
								"data-table__header-cell--drag-over":
									dragOverColKey() === h.col.key &&
									draggingColKey() !== h.col.key,
							}}
							style={columnStyle(h.col)}
							draggable={props.onColumnReorder != null}
							onDragStart={(e) => handleColDragStart(h.col.key, e)}
							onDragOver={(e) => handleColDragOver(h.col.key, e)}
							onDrop={(e) => handleColDrop(h.col.key, e)}
							onDragEnd={handleColDragEnd}
							onDragLeave={() => {
								if (dragOverColKey() === h.col.key) setDragOverColKey(null);
							}}
						>
							{h.col.sortable ? (
								<Button
									class="data-table__header-button"
									classList={{
										"data-table__header-button--active": h.isSorted,
									}}
									onClick={() => props.onSortChange?.(h.col.key)}
								>
									{h.col.label}
									{h.indicator}
								</Button>
							) : (
								h.col.label
							)}
							<div
								class="data-table__resize-handle"
								onMouseDown={(e) => e.preventDefault()}
								onPointerDown={(e) => startColumnResize(e, h.col)}
							/>
						</div>
					)}
				</For>
			</div>
			{/* biome-ignore lint/a11y/useSemanticElements: virtualized grid with absolutely positioned rows; native table layout cannot host it */}
			<div
				class="data-table__scroll"
				ref={containerRef}
				role="grid"
				aria-label={props.ariaLabel}
				aria-owns={headerRowId}
				aria-rowcount={count() + 1}
				aria-colcount={props.columns.length}
				aria-multiselectable={props.multiSelect ?? false}
				aria-activedescendant={activeDescendant()}
				tabIndex={0}
				onClick={handleContainerClick}
				onDragOver={props.onDragOver}
				onDrop={props.onDrop}
			>
				{(props.rowCount ?? props.rows.length) === 0 && props.emptyMessage ? (
					<EmptyState message={props.emptyMessage} />
				) : (
					<div
						class="data-table__spacer"
						style={{
							height: `${virtualizer.getTotalSize()}px`,
							position: "relative",
						}}
					>
						<For each={visibleRows()}>
							{(row) => {
								const data = row.data;
								if (!data) {
									return (
										<div
											aria-hidden="true"
											class="data-table__row data-table__row--placeholder"
											style={`position: absolute; top: ${row.item.start}px; width: 100%;`}
										>
											<For each={props.columns}>
												{(col) => (
													<div
														class="data-table__cell"
														style={columnStyle(col)}
													/>
												)}
											</For>
										</div>
									);
								}
								const key = props.getKey(data, row.index);
								const rowClass = props.getRowClass?.(data) ?? "";
								// NB: read activeKeys inline (not via a local const):
								// only inline member/call expressions become
								// reactive bindings, so a precomputed boolean
								// would freeze the indicator until the next
								// scroll-triggered row re-render.
								return (
									// biome-ignore lint/a11y/useFocusableInteractive: focus stays on the grid (aria-activedescendant); focusable rows would drop focus when virtualized rows unmount
									// biome-ignore lint/a11y/useSemanticElements: row of the virtualized ARIA grid (see grid)
									<div
										id={rowId(row.index)}
										role="row"
										aria-rowindex={row.index + 2}
										aria-selected={isRowSelected(key)}
										class="data-table__row"
										data-active={
											(props.activeKeys?.has(key) ?? false) ? "true" : undefined
										}
										classList={{
											"data-table__row--selected": isRowSelected(key),
											"data-table__row--active":
												props.activeKeys?.has(key) ?? false,
											[rowClass]: rowClass !== "",
										}}
										style={`position: absolute; top: ${row.item.start}px; width: 100%;`}
										draggable={props.onDragStart != null}
										onClick={(e) => handleRowClick(key, row.index, e)}
										onDblClick={() => dispatch("table.activate", key)}
										onContextMenu={(e) =>
											handleRowContextMenu(key, row.index, e)
										}
										onDragStart={(e) => props.onDragStart?.(data, key, e)}
									>
										<For each={props.columns}>
											{(col) => {
												const display = col.render
													? col.render(data)
													: String(
															(data as Record<string, unknown>)[col.key] ?? "",
														);
												const extra = props.getCellClass?.(data, col) ?? "";
												return (
													// biome-ignore lint/a11y/useFocusableInteractive: focus stays on the grid (aria-activedescendant); focusable rows would drop focus when virtualized rows unmount
													// biome-ignore lint/a11y/useSemanticElements: cell of the virtualized ARIA grid (see grid)
													<div
														role="gridcell"
														class="data-table__cell"
														classList={{
															"data-table__cell--right": col.align === "right",
															[extra]: extra !== "",
														}}
														style={columnStyle(col)}
													>
														{display}
													</div>
												);
											}}
										</For>
									</div>
								);
							}}
						</For>
					</div>
				)}
			</div>
			{props.footer}
		</div>
	);
}
