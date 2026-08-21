import { Button } from "@kobalte/core/button";
import { createVirtualizer } from "@tanstack/solid-virtual";
import type { JSX } from "solid-js";
import { createEffect, createMemo, createSignal, For } from "solid-js";
import { type SelectionContext, useAction, useDispatch } from "../../actions";
import type { SortState } from "../../types";
import { EmptyState } from "../ui/EmptyState";
import "./DataTable.css";

export const ROW_HEIGHT = 28;
const OVERSCAN = 8;
const MIN_COL_WIDTH = 40;
const MAX_COL_WIDTH = 600;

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
	getKey: (row: T, index: number) => K;
	columns: DataTableColumn<T>[];
	multiSelect?: boolean;
	selectedKeys: ReadonlySet<K>;
	lastClickedIndex?: number | null;
	onSelectionChange: (keys: Set<K>, lastClickedIndex: number | null) => void;
	onActivate: (key: K) => void;
	sortState?: SortState<string>;
	onSortChange?: (key: string) => void;
	onColumnResize?: (key: string, width: number) => void;
	onColumnReorder?: (newOrder: string[]) => void;
	emptyMessage?: string;
	footer?: JSX.Element;
	getCellClass?: (row: T, column: DataTableColumn<T>) => string;
	getRowClass?: (row: T) => string;
	onDeleteKey?: () => void;
	onCopyKey?: () => void;
	onPasteKey?: () => void;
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

	const [scrollTick, setScrollTick] = createSignal(0);
	const [draggingColKey, setDraggingColKey] = createSignal<string | null>(null);
	const [dragOverColKey, setDragOverColKey] = createSignal<string | null>(null);
	const [lastExtendIndex, setLastExtendIndex] = createSignal<number | null>(
		null,
	);

	const virtualizer = createVirtualizer({
		get count() {
			return props.rows.length;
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
			.filter((item) => item.index >= 0 && item.index < props.rows.length)
			.map((item) => ({
				item,
				key: props.getKey(props.rows[item.index], item.index),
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

	createEffect(() => {
		const idx = props.lastClickedIndex;
		if (idx != null && idx >= 0 && idx < props.rows.length) {
			virtualizer.scrollToIndex(idx, { align: "auto" });
		}
	});

	createEffect(() => {
		const idx = lastExtendIndex();
		if (idx != null && idx >= 0 && idx < props.rows.length) {
			virtualizer.scrollToIndex(idx, { align: "auto" });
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
		const count = props.rows.length;
		if (count === 0) return;
		if (!extend) {
			const from = props.lastClickedIndex;
			let next: number;
			if (from == null || from < 0) {
				next = direction === "down" ? 0 : count - 1;
			} else {
				next =
					direction === "down"
						? Math.min(from + 1, count - 1)
						: Math.max(from - 1, 0);
			}
			props.onSelectionChange(
				new Set<K>([props.getKey(props.rows[next], next)]),
				next,
			);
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
			const next = direction === "down" ? 0 : count - 1;
			props.onSelectionChange(
				new Set<K>([props.getKey(props.rows[next], next)]),
				next,
			);
			setLastExtendIndex(next);
			return;
		}
		const next =
			direction === "down"
				? Math.min(from + 1, count - 1)
				: Math.max(from - 1, 0);
		if (next === from) return;
		const keys = new Set<K>(props.selectedKeys);
		const nextKey = props.getKey(props.rows[next], next);
		if (keys.has(nextKey)) {
			if (tip != null) {
				keys.delete(props.getKey(props.rows[tip], tip));
			}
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
	const activate = (ctx?: unknown) => {
		if (ctx !== undefined) {
			props.onActivate(ctx as K);
			return;
		}
		const first = props.selectedKeys.values().next().value;
		if (first !== undefined) props.onActivate(first);
	};
	const selectAll = () =>
		props.onSelectionChange(
			new Set<K>(props.rows.map((row, index) => props.getKey(row, index))),
			null,
		);
	const selectBoundary = (index: number, extend: boolean) => {
		if (props.rows.length === 0) return;
		if (!extend || props.lastClickedIndex == null) {
			setLastExtendIndex(null);
			props.onSelectionChange(
				new Set<K>([props.getKey(props.rows[index], index)]),
				index,
			);
			return;
		}
		setLastExtendIndex(null);
		const from = Math.min(props.lastClickedIndex, index);
		const to = Math.max(props.lastClickedIndex, index);
		const keys = new Set<K>();
		for (let i = from; i <= to; i++) keys.add(props.getKey(props.rows[i], i));
		props.onSelectionChange(keys, props.lastClickedIndex);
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
		when: tableOwnsFocus,
		run: (ctx) => {
			const c = ctx as SelectionContext;
			setLastExtendIndex(null);
			props.onSelectionChange(new Set<K>([c.key as K]), c.index);
		},
	});
	useAction({
		id: "table.range-select",
		when: tableOwnsFocus,
		run: (ctx) => {
			const c = ctx as SelectionContext;
			setLastExtendIndex(null);
			const from = Math.min(props.lastClickedIndex!, c.index);
			const to = Math.max(props.lastClickedIndex!, c.index);
			const keys = new Set<K>();
			for (let i = from; i <= to; i++) keys.add(props.getKey(props.rows[i], i));
			props.onSelectionChange(keys, props.lastClickedIndex ?? null);
		},
	});
	useAction({
		id: "table.toggle-select",
		when: tableOwnsFocus,
		run: (ctx) => {
			const c = ctx as SelectionContext;
			setLastExtendIndex(null);
			const next = new Set<K>(props.selectedKeys);
			if (next.has(c.key as K)) next.delete(c.key as K);
			else next.add(c.key as K);
			props.onSelectionChange(next, c.index);
		},
	});
	useAction({
		id: "table.select-next",
		when: tableOwnsFocus,
		run: () => moveSelection("down"),
	});
	useAction({
		id: "table.select-previous",
		when: tableOwnsFocus,
		run: () => moveSelection("up"),
	});
	useAction({
		id: "table.select-first",
		when: tableOwnsFocus,
		run: () => selectBoundary(0, false),
	});
	useAction({
		id: "table.select-last",
		when: tableOwnsFocus,
		run: () => selectBoundary(props.rows.length - 1, false),
	});
	useAction({
		id: "table.extend-selection-down",
		when: tableOwnsFocus,
		run: () => moveSelection("down", true),
	});
	useAction({
		id: "table.extend-selection-up",
		when: tableOwnsFocus,
		run: () => moveSelection("up", true),
	});
	useAction({
		id: "table.extend-selection-first",
		when: tableOwnsFocus,
		run: () => selectBoundary(0, true),
	});
	useAction({
		id: "table.extend-selection-last",
		when: tableOwnsFocus,
		run: () => selectBoundary(props.rows.length - 1, true),
	});
	useAction({
		id: "table.page-up",
		when: tableOwnsFocus,
		run: () => page("up"),
	});
	useAction({
		id: "table.page-down",
		when: tableOwnsFocus,
		run: () => page("down"),
	});
	useAction({
		id: "table.activate",
		when: (e) => tableOwnsFocus(e) && props.selectedKeys.size > 0,
		run: activate,
	});
	useAction({
		id: "table.clear-selection",
		when: tableOwnsFocus,
		run: () => {
			setLastExtendIndex(null);
			props.onSelectionChange(new Set<K>(), null);
		},
	});
	useAction({
		id: "table.select-all",
		when: (e) => tableOwnsFocus(e) && !!props.multiSelect,
		run: selectAll,
	});
	useAction({
		id: "table.copy",
		when: tableOwnsFocus,
		run: () => props.onCopyKey?.(),
	});
	useAction({
		id: "table.paste",
		when: tableOwnsFocus,
		run: () => props.onPasteKey?.(),
	});
	useAction({
		id: "table.delete",
		when: (e) => tableOwnsFocus(e) && props.selectedKeys.size > 0,
		run: () => props.onDeleteKey?.(),
	});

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
			<div class="data-table__header">
				<For each={headerCols()}>
					{(h) => (
						<div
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
			<div
				class="data-table__scroll"
				ref={containerRef}
				tabIndex={0}
				onClick={handleContainerClick}
				onDragOver={props.onDragOver}
				onDrop={props.onDrop}
			>
				{props.rows.length === 0 && props.emptyMessage ? (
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
								const data = props.rows[row.item.index];
								const rowClass = props.getRowClass?.(data) ?? "";
								return (
									<div
										class="data-table__row"
										classList={{
											"data-table__row--selected": props.selectedKeys.has(
												row.key,
											),
											[rowClass]: rowClass !== "",
										}}
										style={`position: absolute; top: ${row.item.start}px; width: 100%;`}
										draggable={props.onDragStart != null}
										onClick={(e) => handleRowClick(row.key, row.item.index, e)}
										onDblClick={() => dispatch("table.activate", row.key)}
										onDragStart={(e) => props.onDragStart?.(data, row.key, e)}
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
													<div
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
