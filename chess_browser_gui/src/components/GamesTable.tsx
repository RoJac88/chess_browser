import { createMemo } from "solid-js";
import type { GameRecord, GameResult } from "../commands";
import type { GameTransferPayload } from "../gameTransfer";
import { setGameTransfer } from "../gameTransfer";

import type { SortState } from "../lib/composables";
import type { DataTableColumn } from "./DataTable";
import { DataTable } from "./DataTable";

interface GamesTableProps {
	allGames: GameRecord[];
	displayIds: number[];
	rowCount?: number;
	getGameAt?: (index: number) => GameRecord | undefined;
	/** Omitted for read-only consumers (e.g. the game-viewer Games tab). */
	selection?: Set<number>;
	selectAllActive?: boolean;
	lastClickedIndex?: number | null;
	/** Game ids rendered with the open/active indicator. */
	activeIds?: ReadonlySet<number>;
	/** Extra gate for the table's keyboard actions (modal guard). */
	tableActionsEnabled?: () => boolean;
	columns: ColumnDef[];
	sortState: SortState;
	onSortChange: (column: keyof GameRecord) => void;
	onSelectionChange?: (
		keys: Set<number>,
		lastClickedIndex: number | null,
	) => void;
	onToggleExclude?: (id: number) => void;
	onSelectAll?: () => void;
	onColumnResize: (key: string, width: number) => void;
	onColumnReorder?: (newOrder: string[]) => void;
	onActivate: (id: number) => void;
	onDeleteKey?: () => void;
	onCopyKey?: () => void;
	onPasteKey?: () => void;
	onRowContextMenu?: (id: number, e: MouseEvent) => void;
	transfer?: GameTransferPayload;
	onDrop?: (e: DragEvent) => void;
	onDragOver?: (e: DragEvent) => void;
}

const RESULT_CLASS: Partial<Record<GameResult, string>> = {
	"1-0": "data-table__cell--result-w",
	"0-1": "data-table__cell--result-b",
	"1/2-1/2": "data-table__cell--result-d",
};

/** Shared fallbacks for read-only consumers without a selection model. */
const EMPTY_SELECTION: ReadonlySet<number> = new Set();
function noopSelectionChange(): void {}

export function GamesTable(props: GamesTableProps) {
	const gameMap = createMemo(
		() => new Map(props.allGames.map((g) => [g.id, g])),
	);

	const rows = createMemo(() =>
		props.displayIds
			.map((id) => gameMap().get(id))
			.filter((g): g is GameRecord => g != null),
	);

	const columns = createMemo<DataTableColumn<GameRecord>[]>(() =>
		props.columns.map((c) => ({
			key: c.key,
			label: c.label,
			width: c.width,
			align: NUMERIC_COLUMNS.has(c.key) ? "right" : "left",
			sortable: c.sortable,
			render: (g) => (g[c.key] != null ? String(g[c.key]) : ""),
		})),
	);

	const getCellClass = (game: GameRecord, col: DataTableColumn<GameRecord>) => {
		if (col.key !== "result") return "";
		// Backend results are always one of the four GameResult literals; the
		// generated type is plain string, so narrow for the lookup (with the
		// pre-existing unknown-result fallback).
		return RESULT_CLASS[game.result as GameResult] ?? "";
	};

	return (
		<DataTable<GameRecord, number>
			rows={rows()}
			rowCount={props.rowCount}
			getRowAt={props.getGameAt}
			getKey={(g) => g.id}
			columns={columns()}
			ariaLabel="Games"
			multiSelect
			selectedKeys={props.selection ?? EMPTY_SELECTION}
			selectAllActive={props.selectAllActive}
			activeKeys={props.activeIds}
			actionsEnabled={props.tableActionsEnabled}
			lastClickedIndex={props.lastClickedIndex ?? null}
			onSelectionChange={props.onSelectionChange ?? noopSelectionChange}
			onToggleExclude={props.onToggleExclude}
			onSelectAll={props.onSelectAll}
			onActivate={props.onActivate}
			sortState={props.sortState}
			onSortChange={(key) => props.onSortChange(key as keyof GameRecord)}
			onColumnResize={props.onColumnResize}
			onColumnReorder={props.onColumnReorder}
			getCellClass={getCellClass}
			getRowClass={(g) => (g.deleted ? "data-table__row--deleted" : "")}
			onDeleteKey={props.onDeleteKey}
			onCopyKey={props.onCopyKey}
			onPasteKey={props.onPasteKey}
			onRowContextMenu={
				props.onRowContextMenu &&
				((id, _index, e) => props.onRowContextMenu?.(id, e))
			}
			onDragStart={(_game, key, e) => {
				if (!props.transfer) return;
				const source = props.transfer.sources[0];
				if (props.selectAllActive) {
					// Payload already describes the whole matching selection.
					setGameTransfer(e, props.transfer);
					return;
				}
				const ids = source.sourceIds.includes(Number(key))
					? source.sourceIds
					: [Number(key)];
				source.sourceIds = ids;
				source.count = ids.length;
				setGameTransfer(e, props.transfer);
			}}
			onDragOver={(e) => {
				if (props.onDragOver) {
					e.preventDefault();
					props.onDragOver(e);
				}
			}}
			onDrop={props.onDrop}
		/>
	);
}
/** Columns holding numbers: right-aligned so digits line up. */
const NUMERIC_COLUMNS = new Set<keyof GameRecord>([
	"id",
	"white_elo",
	"black_elo",
	"moves",
]);

export interface ColumnDef {
	key: keyof GameRecord;
	label: string;
	width: number;
	sortable: boolean;
	visible: boolean;
}

export const DEFAULT_COLUMNS: ColumnDef[] = [
	{ key: "id", label: "#", width: 56, sortable: true, visible: true },
	{ key: "white", label: "White", width: 140, sortable: true, visible: true },
	{
		key: "white_elo",
		label: "W Elo",
		width: 64,
		sortable: true,
		visible: true,
	},
	{ key: "black", label: "Black", width: 140, sortable: true, visible: true },
	{
		key: "black_elo",
		label: "B Elo",
		width: 64,
		sortable: true,
		visible: true,
	},
	{ key: "event", label: "Event", width: 180, sortable: true, visible: true },
	{ key: "date", label: "Date", width: 96, sortable: true, visible: true },
	{ key: "result", label: "Result", width: 72, sortable: true, visible: true },
	{ key: "moves", label: "Moves", width: 64, sortable: true, visible: true },
	// Both sort by ECO code, then by name within a code.
	{ key: "eco", label: "ECO", width: 56, sortable: true, visible: true },
	{
		key: "opening",
		label: "Opening",
		width: 220,
		sortable: true,
		visible: true,
	},
	{ key: "site", label: "Site", width: 140, sortable: true, visible: false },
	{ key: "round", label: "Round", width: 64, sortable: true, visible: false },
];
