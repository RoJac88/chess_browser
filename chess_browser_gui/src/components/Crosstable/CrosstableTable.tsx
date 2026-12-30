import { createVirtualizer } from "@tanstack/solid-virtual";
import type { JSX } from "solid-js";
import { createMemo, createSignal, For, Show } from "solid-js";

const ROW_HEIGHT = 28;
const OVERSCAN = 10;
/** Shorter tables are simply rendered whole. */
const VIRTUAL_FROM = 100;

export interface CrosstableColumn {
	id: string;
	header: string;
	/** Spells out an abbreviated header. */
	title?: string;
	/** Width in digits, without the cell's padding. */
	width: number;
	align?: "left" | "center" | "right";
	/** Stands out as the row's result. */
	strong?: boolean;
	render: (player: number, index: number) => JSX.Element;
}

interface CrosstableTableProps {
	label: string;
	/** Indexes into the crosstable's players. */
	rows: readonly number[];
	/** The first two columns stay in view when scrolling sideways. */
	columns: readonly CrosstableColumn[];
	/** Rows to mark: the players of the game the table was opened from. */
	marked: ReadonlySet<number>;
	/** The scrolling ancestor, once it is in the document. */
	scrollElement: () => HTMLElement | undefined;
}

/** Tabular digits can be wider than the plain zero that `ch` measures. */
const DIGIT_WIDTH = 1.2;

const columnWidth = (column: CrosstableColumn) =>
	`calc(${column.width * DIGIT_WIDTH}ch + 2 * var(--spacing-sm))`;

/** A table that may have a thousand rows and dozens of columns: only the
 * rows in view exist, between two spacers. */
export function CrosstableTable(props: CrosstableTableProps) {
	// The virtualizer's item list doesn't notify memos by itself.
	const [scrollTick, setScrollTick] = createSignal(0);
	const virtualizer = createVirtualizer({
		get count() {
			return props.rows.length;
		},
		getScrollElement: () => props.scrollElement() ?? null,
		estimateSize: () => ROW_HEIGHT,
		overscan: OVERSCAN,
		onChange: () => setScrollTick((tick) => tick + 1),
	});

	const range = createMemo(
		() => {
			const count = props.rows.length;
			if (count < VIRTUAL_FROM) return { start: 0, end: count };
			scrollTick();
			const items = virtualizer.getVirtualItems();
			return {
				start: items[0]?.index ?? 0,
				end: Math.min((items[items.length - 1]?.index ?? -1) + 1, count),
			};
		},
		undefined,
		{ equals: (a, b) => a.start === b.start && a.end === b.end },
	);
	/** Indexes rather than row values, so rows that stay in view are kept. */
	const visible = createMemo(() => {
		const { start, end } = range();
		return Array.from({ length: end - start }, (_, i) => start + i);
	});

	const cellClass = (column: CrosstableColumn, position: number) => ({
		"crosstable__cell--rank": position === 0,
		"crosstable__cell--player": position === 1,
		"crosstable__cell--center": column.align === "center",
		"crosstable__cell--right": column.align === "right",
		"crosstable__cell--strong": column.strong,
	});

	const spacer = (rows: number) => (
		<Show when={rows > 0}>
			<tr>
				<td
					class="crosstable__spacer"
					colSpan={props.columns.length}
					style={{ height: `${rows * ROW_HEIGHT}px` }}
				/>
			</tr>
		</Show>
	);

	return (
		<table
			class="crosstable__table"
			aria-label={props.label}
			aria-rowcount={props.rows.length + 1}
			style={{
				width: `calc(${props.columns.map(columnWidth).join(" + ")})`,
				"--crosstable-rank-width": columnWidth(props.columns[0]),
			}}
		>
			<colgroup>
				<For each={props.columns}>
					{(column) => <col style={{ width: columnWidth(column) }} />}
				</For>
			</colgroup>
			<thead>
				<tr aria-rowindex={1}>
					<For each={props.columns}>
						{(column, position) => (
							<th
								scope="col"
								class="crosstable__cell crosstable__cell--header"
								classList={cellClass(column, position())}
								title={column.title}
							>
								{column.header}
							</th>
						)}
					</For>
				</tr>
			</thead>
			<tbody>
				{spacer(range().start)}
				<For each={visible()}>
					{(index) => (
						<tr
							class="crosstable__row"
							classList={{
								"crosstable__row--marked": props.marked.has(props.rows[index]),
							}}
							aria-rowindex={index + 2}
						>
							<For each={props.columns}>
								{(column, position) => (
									<td
										class="crosstable__cell"
										classList={cellClass(column, position())}
									>
										{column.render(props.rows[index], index)}
									</td>
								)}
							</For>
						</tr>
					)}
				</For>
				{spacer(props.rows.length - range().end)}
			</tbody>
		</table>
	);
}
