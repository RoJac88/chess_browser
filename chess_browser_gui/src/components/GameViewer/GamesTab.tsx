import { createEffect, createMemo, createSignal, Show } from "solid-js";
import {
	applyColumnOrder,
	useColumnDefaults,
	useColumnOrder,
	useColumnWidths,
	usePersistedSort,
} from "../../lib/composables";
import type { PlaylistPayload } from "../../lib/playlist";
import { useConfig } from "../../stores/configStore";
import { applyColumnDefaults, sortGames } from "../../utils";
import { DEFAULT_COLUMNS, GamesTable } from "../GamesTable";
import { Button } from "../ui/Button";
import { LoadingState } from "../ui/LoadingState";
import { StatusMessage } from "../ui/StatusMessage";
import "./GamesTab.css";

export interface GamesTabNotice {
	variant: "info" | "warning" | "danger";
	message: string;
}

interface GamesTabProps {
	playlist: PlaylistPayload;
	notice: GamesTabNotice | null;
	refreshing: boolean;
	currentGameId: number;
	/** Suspends the table's keyboard actions while a modal owns input. */
	inputEnabled: () => boolean;
	onActivate: (id: number) => void;
	onRefresh: () => void;
	onDismissNotice: () => void;
}

/**
 * Read-only playlist table for the game viewer: the shared sortable /
 * reorderable games table with the active-game indicator, and nothing
 * else — no toolbar, status bar, selection model, drag-and-drop or
 * context menus. A banner above the table carries snapshot info and the
 * explicit refresh action.
 */
export function GamesTab(props: GamesTabProps) {
	const { columnDefaults } = useColumnDefaults(useConfig().config);
	const { sortState, handleSortChange } = usePersistedSort();
	const { columnWidths, handleColumnResize } = useColumnWidths();
	const { columnOrder, handleColumnReorder } = useColumnOrder();

	const columns = () =>
		applyColumnOrder(
			applyColumnDefaults(DEFAULT_COLUMNS, columnDefaults())
				.filter((c) => c.visible)
				.map((c) => ({ ...c, width: columnWidths()[c.key] ?? c.width })),
			columnOrder(),
		);

	const sortedGames = createMemo(() =>
		sortGames(props.playlist.games, sortState()),
	);
	const displayIds = createMemo(() => sortedGames().map((g) => g.id));
	const activeIds = createMemo(() => new Set([props.currentGameId]));
	const activeIndex = createMemo(() =>
		displayIds().indexOf(props.currentGameId),
	);
	// Local single-selection so keyboard activation (Enter) works; the
	// list is otherwise read-only (no select-all, bulk ops or drag-drop).
	const [selection, setSelection] = createSignal<Set<number>>(new Set());
	const [lastClicked, setLastClicked] = createSignal<number | null>(null);
	// A game switch drops the stale selection so the scroll position and
	// the active indicator follow the shown game.
	createEffect(() => {
		props.currentGameId;
		setSelection(new Set<number>());
		setLastClicked(null);
	});

	return (
		<div
			class="games-tab"
			onContextMenu={(e) => {
				e.preventDefault();
				e.stopPropagation();
			}}
		>
			<Show when={props.notice}>
				{(notice) => (
					<div class="games-tab__banner">
						<StatusMessage
							variant={notice().variant}
							class="status-message--standalone"
							onDismiss={
								notice().variant === "danger"
									? props.onDismissNotice
									: undefined
							}
							actions={
								<Button
									variant="ghost"
									size="sm"
									type="button"
									disabled={props.refreshing}
									onClick={props.onRefresh}
								>
									{props.refreshing ? "Refreshing..." : "Refresh list"}
								</Button>
							}
						>
							{notice().message}
						</StatusMessage>
					</div>
				)}
			</Show>
			<Show when={props.refreshing}>
				<LoadingState label="Refreshing list..." />
			</Show>
			<div class="games-tab__table-area">
				<GamesTable
					allGames={sortedGames()}
					displayIds={displayIds()}
					selection={selection()}
					activeIds={activeIds()}
					lastClickedIndex={lastClicked() ?? activeIndex()}
					tableActionsEnabled={props.inputEnabled}
					columns={columns()}
					sortState={sortState()}
					onSortChange={handleSortChange}
					onSelectionChange={(keys: Set<number>, index: number | null) => {
						setSelection(keys);
						setLastClicked(index);
					}}
					onColumnResize={handleColumnResize}
					onColumnReorder={handleColumnReorder}
					onActivate={props.onActivate}
				/>
			</div>
		</div>
	);
}
