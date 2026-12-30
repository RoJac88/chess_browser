import { createEffect, createSignal, Show } from "solid-js";
import { useAction, useDispatch } from "../../actions";
import type { EntityEntry, GameFilter, OpenDatabase } from "../../commands";
import {
	cancelIndexRebuild,
	createGameAnalysisTask,
	createMaintenanceTask,
	type EngineConfig,
	extractError,
} from "../../commands";
import {
	applyColumnOrder,
	useColumnDefaults,
	useColumnOrder,
	useColumnWidths,
	usePersistedSort,
} from "../../lib/composables";
import {
	buildPlaylist,
	playlistKeyFor,
	writePlaylist,
} from "../../lib/playlist";
import { showError } from "../../notify";
import { useConfig } from "../../stores/configStore";
import { openTasksTab, useTasks } from "../../stores/tasksStore";
import {
	applyColumnDefaults,
	loadActiveTab,
	loadLastOpenedDir,
	saveActiveTab,
} from "../../utils";
import {
	openCrosstableWindow,
	openNewGameWindow,
	openStoredGameWindow,
} from "../../webview";
import { getWindowKind } from "../../windowKind";
import { ROW_HEIGHT } from "../DataTable";
import { DEFAULT_COLUMNS, GamesTable } from "../GamesTable";
import { PropertiesDialog } from "../PropertiesDialog";
import { PurgeDialog } from "../PurgeDialog";
import { SettingsModal } from "../SettingsModal";
import { ConfirmDialog } from "../ui/ConfirmDialog";
import { LoadingState } from "../ui/LoadingState";
import { StatusBar } from "../ui/StatusBar";
import { AnalyzeGamesDialog } from "./AnalyzeGamesDialog";
import { ClipboardSourceDialog } from "./ClipboardSourceDialog";
import type { DatabaseTab } from "./DatabaseTabs";
import { DatabaseTrackersDialog } from "./DatabaseTrackersDialog";
import { DbEmptyContextMenu } from "./DbEmptyContextMenu";
import { DbEntityTab } from "./DbEntityTab";
import { DbGamesContextMenu } from "./DbGamesContextMenu";
import { DbPickers } from "./DbPickers";
import { DbStatusBanners } from "./DbStatusBanners";
import { FilterDialog } from "./FilterDialog";
import { GamesToolbar } from "./GamesToolbar";
import { useClipboardActions } from "./hooks/useClipboardActions";
import { useDatabaseTrackers } from "./hooks/useDatabaseTrackers";
import { useDbStatus } from "./hooks/useDbStatus";
import { useGameDeletion } from "./hooks/useGameDeletion";
import { useGameSelection } from "./hooks/useGameSelection";
import { useGamesQuery } from "./hooks/useGamesQuery";
import { useGameTransfers } from "./hooks/useGameTransfers";
import "./DatabasePane.css";

interface DatabasePaneProps {
	database: OpenDatabase;
	initialFilter?: GameFilter;
	onClose: () => void;
	isAppClipboard?: boolean;
	onConvertSuccess?: (db: OpenDatabase) => void;
}

export function DatabasePane(props: DatabasePaneProps) {
	let gamesTableAreaRef: HTMLDivElement | undefined;
	const dispatch = useDispatch();
	const { sortState, handleSortChange } = usePersistedSort();
	const { columnWidths, handleColumnResize } = useColumnWidths();
	const { columnDefaults } = useColumnDefaults(useConfig().config);
	const { columnOrder, handleColumnReorder } = useColumnOrder();

	const savedTab = loadActiveTab();
	const [activeTab, setActiveTab] = createSignal<DatabaseTab>(
		savedTab === "games" || savedTab === "players" || savedTab === "events"
			? savedTab
			: "games",
	);
	const [filterOpen, setFilterOpen] = createSignal(false);
	const [emptyContextMenu, setEmptyContextMenu] = createSignal<{
		x: number;
		y: number;
	} | null>(null);
	const [gamesContextMenu, setGamesContextMenu] = createSignal<{
		x: number;
		y: number;
		/** The right-clicked game. */
		id: number;
	} | null>(null);
	const [propertiesOpen, setPropertiesOpen] = createSignal(false);
	const [purgeOpen, setPurgeOpen] = createSignal(false);
	const [trackersOpen, setTrackersOpen] = createSignal(false);
	const [trackersSettingsOpen, setTrackersSettingsOpen] = createSignal(false);

	const isPgn = () => props.database.kind === "pgn";
	const isChessbase = () => props.database.kind === "chessbase";

	const trackers = useDatabaseTrackers(props);
	const status = useDbStatus(props);
	const selection = useGameSelection(props);
	const query = useGamesQuery(props, {
		sortState,
		activeTab,
		resetSelection: selection.resetSelection,
		showGamesTab: () => setActiveTab("games"),
		onGamesChanged: () => {
			selection.clearSelection();
			deletion.closeDeleteDialog();
		},
	});
	const deletion = useGameDeletion(props, selection, query.refreshGames);

	// Engine analysis of the selected games (background task; the backend
	// saves each annotated game back into this database).
	const tasks = useTasks();
	const globalConfig = useConfig();
	const [analyzeOpen, setAnalyzeOpen] = createSignal(false);
	const [analyzeBusy, setAnalyzeBusy] = createSignal(false);
	const [analyzeError, setAnalyzeError] = createSignal<string | null>(null);
	const canAnalyze = () =>
		!isChessbase() &&
		!selection.restoreMode() &&
		selection.selectedCount() > 0 &&
		!!selection.currentSelector();
	function openAnalyze() {
		if (!canAnalyze()) return;
		setAnalyzeError(null);
		setAnalyzeOpen(true);
	}
	async function startAnalysis(engine: EngineConfig, depth: number) {
		const selector = selection.currentSelector();
		if (!selector) return;
		setAnalyzeBusy(true);
		setAnalyzeError(null);
		try {
			const task = await createGameAnalysisTask(engine, depth, {
				kind: "stored",
				dbPath: props.database.path,
				dbName: props.database.name,
				selector,
			});
			tasks.upsert(task);
			setAnalyzeOpen(false);
		} catch (e) {
			setAnalyzeError(extractError(e).message);
		} finally {
			setAnalyzeBusy(false);
		}
	}
	const clipboard = useClipboardActions(props, selection, {
		totalCount: query.totalCount,
		closeDeleteDialog: deletion.closeDeleteDialog,
	});
	const transfers = useGameTransfers(props, selection);

	createEffect(() => {
		saveActiveTab(activeTab());
	});

	const handleActivate = (id: number) => {
		const openWithoutPlaylist = () =>
			openStoredGameWindow({
				kind: "database",
				path: props.database.path,
				format: props.database.kind,
				gameId: id,
			});
		// Positional index of the activated game in the active filter/sort
		// order, resolved from the paged cache (activation always targets a
		// loaded row, so its page is present).
		const loaded = query.findLoadedGame(id);
		if (loaded?.game.deleted) return;
		if (!loaded || query.totalCount() <= 1) {
			openWithoutPlaylist();
			return;
		}
		// Snapshot the current game plus its neighbours for the viewer
		// Games tab; a slow or failed build must never block opening.
		void buildPlaylist(
			{
				format: props.database.kind,
				path: props.database.path,
				filter: query.activeFilter(),
				sort: sortState(),
			},
			loaded.index,
			id,
		)
			.then((payload) => {
				const key = playlistKeyFor(props.database.path, id);
				writePlaylist(key, payload);
				openStoredGameWindow({
					kind: "database",
					path: props.database.path,
					format: props.database.kind,
					gameId: id,
					playlistKey: key,
				});
			})
			.catch(() => openWithoutPlaylist());
	};

	const openCrosstable = (id: number) =>
		openCrosstableWindow({
			path: props.database.path,
			format: props.database.kind,
			gameId: id,
		});

	/** The one selected game, when a crosstable can be made for it. */
	const crosstableGame = (): number | null => {
		if (selection.allMatching() || selection.selectedCount() !== 1) return null;
		const [id] = selection.selection();
		return query.findLoadedGame(id)?.game.deleted ? null : id;
	};

	const handleOpenPlayer = (player: EntityEntry) => {
		setActiveTab("games");
		query.setActiveFilter({ player: player.name });
	};

	const handleOpenEvent = (event: EntityEntry) => {
		setActiveTab("games");
		query.setActiveFilter({ event: event.name });
	};

	const handleEmptyContextMenu = (e: MouseEvent) => {
		if ((e.target as HTMLElement).closest(".data-table__row")) return;
		e.preventDefault();
		setGamesContextMenu(null);
		setEmptyContextMenu({ x: e.clientX, y: e.clientY });
	};

	/** Right-click on a game; the table has already made it part of the
	 * selection, so the menu's items act on the selection. */
	const handleGameContextMenu = (id: number, e: MouseEvent) => {
		setEmptyContextMenu(null);
		setGamesContextMenu({ x: e.clientX, y: e.clientY, id });
	};

	const selectAllGames = () => {
		selection.setAllMatching({
			filterSnapshot: query.activeFilter(),
			snapshotTotal: query.totalCount(),
		});
		selection.handleSelectionChange(new Set(), null);
	};

	const handlePurgeConfirm = () => {
		setPurgeOpen(false);
		createMaintenanceTask("purge", props.database.path)
			.then(() => openTasksTab())
			.catch((e) =>
				showError("Could not start purge", extractError(e).message),
			);
	};

	const handleCreate = () => {
		if (isChessbase()) {
			showError(
				"Read-only database",
				"ChessBase databases are read-only — create a new game in the clipboard or a writable database.",
			);
			return;
		}
		openNewGameWindow({
			kind: "database",
			path: props.database.path,
			format: isPgn() ? "pgn" : "chess_browser",
		});
	};

	const focusGames = () => {
		setActiveTab("games");
		requestAnimationFrame(() => {
			const scroll = gamesTableAreaRef?.querySelector<HTMLElement>(
				".data-table__scroll",
			);
			if (!scroll) return;
			scroll.focus();
			const total = query.totalCount();
			if (total === 0) return;
			const index = Math.min(
				Math.max(Math.floor(scroll.scrollTop / ROW_HEIGHT), 0),
				total - 1,
			);
			const game = query.getGameAt(index);
			if (game && !game.deleted) {
				selection.handleSelectionChange(new Set([game.id]), index);
			}
		});
	};

	useAction({ id: "db.focus-games", run: focusGames });
	useAction({
		id: "db.toggle-filter",
		run: () => setFilterOpen((prev) => !prev),
	});
	useAction({ id: "db.clear-filter", run: () => query.setActiveFilter({}) });
	useAction({
		id: "game.new-game",
		run: () => {
			if (getWindowKind() === "database") handleCreate();
		},
	});
	useAction({
		id: "db.open-crosstable",
		when: () => crosstableGame() !== null,
		run: () => {
			const id = crosstableGame();
			if (id !== null) openCrosstable(id);
		},
	});
	useAction({
		id: "db.append-to-app-clipboard",
		run: clipboard.handleAppendToAppClipboard,
	});
	useAction({
		id: "db.delete-games",
		when: () => !isChessbase(),
		run: deletion.handleDelete,
	});
	useAction({
		id: "db.analyze-games",
		when: canAnalyze,
		run: openAnalyze,
	});
	useAction({
		id: "db.import",
		when: () => !isChessbase(),
		run: transfers.openImportPicker,
	});
	useAction({
		id: "db.export-selection",
		when: () => !!selection.currentSelector(),
		run: transfers.openExportPicker,
	});
	useAction({ id: "db.open-properties", run: () => setPropertiesOpen(true) });
	// App clipboard peculiarities (frontend-only)
	useAction({
		id: "clipboard.move-games",
		when: () => !!props.isAppClipboard,
		run: clipboard.handleMoveToSystem,
	});
	useAction({
		id: "clipboard.clear-app-clipboard",
		when: () => !!props.isAppClipboard,
		run: clipboard.handleClearAppClipboard,
	});

	const columns = () =>
		applyColumnOrder(
			applyColumnDefaults(DEFAULT_COLUMNS, columnDefaults())
				.filter((c) => c.visible)
				.map((c) => ({ ...c, width: columnWidths()[c.key] ?? c.width })),
			columnOrder(),
		);

	return (
		<div class="database-pane">
			<DbStatusBanners
				rebuildProgress={status.rebuildProgress()}
				cancelRebuild={() =>
					cancelIndexRebuild(props.database.path).catch(() => {})
				}
				isChessbase={isChessbase()}
				onConvert={status.convertToCbdb}
				isOldCbdb={status.isOldCbdb()}
				onMigrate={status.migrate}
				onIncompatibleClose={props.onClose}
				onDismissOldCbdb={status.dismissOldCbdb}
				openingsMissing={status.openingsMissing()}
				classifyProgress={status.classifyProgress()}
				onClassifyOpenings={status.classifyOpenings}
				onDismissOpeningsMissing={status.dismissOpeningsMissing}
				pgnErrors={query.pgnErrors()}
				onDismissPgnErrors={query.dismissPgnErrors}
				loadError={query.loadError()}
				onLoadErrorClose={props.onClose}
			/>
			<Show when={!query.loadError()}>
				<div
					class="database-pane__tab-content"
					classList={{
						"database-pane__tab-content--active": activeTab() === "games",
					}}
				>
					<GamesToolbar
						dispatch={dispatch}
						filterOpen={filterOpen()}
						filterActive={query.filterActive()}
						selectionCount={selection.selectedCount()}
						restoreMode={selection.restoreMode()}
						deleting={deletion.deleting()}
						showFilter={true}
						showCreateGame={!isChessbase()}
						showDelete={!isChessbase()}
						showAnalyze={!isChessbase()}
						analyzeDisabled={!canAnalyze()}
						showCopy={!props.isAppClipboard}
						showAppend={!props.isAppClipboard}
						showPaste={!isChessbase() && !props.isAppClipboard}
						showImport={!isChessbase()}
						showMoveToSystem={!!props.isAppClipboard}
						showClearAppClipboard={!!props.isAppClipboard}
						moving={clipboard.moving()}
						clearing={clipboard.clearing()}
						totalCount={query.totalCount()}
						showTrackers={trackers.canTrack()}
						trackerDueCount={trackers.dueCount()}
						trackersBusy={trackers.runBusy()}
						onOpenTrackers={() => setTrackersOpen(true)}
					/>
					<Show when={filterOpen()}>
						<FilterDialog
							initialFilter={query.activeFilter()}
							onClose={() => setFilterOpen(false)}
							onApply={(filter) => query.setActiveFilter(filter)}
							showBoard={!isPgn()}
						/>
					</Show>
					<div
						class="database-pane__table-area"
						ref={gamesTableAreaRef}
						onContextMenu={handleEmptyContextMenu}
					>
						<Show when={query.loading()}>
							<LoadingState label="Loading games…" />
						</Show>
						<Show when={!query.loading() && query.filterLoading()}>
							<LoadingState label="Filtering games…" />
						</Show>
						<Show when={!query.loading() && !query.filterLoading()}>
							<GamesTable
								allGames={[]}
								displayIds={[]}
								rowCount={query.totalCount()}
								getGameAt={query.getGameAt}
								selection={selection.selection()}
								selectAllActive={!!selection.allMatching()}
								columns={columns()}
								sortState={sortState()}
								lastClickedIndex={selection.lastClickedIndex()}
								onSortChange={handleSortChange}
								onSelectionChange={(keys, index) => {
									selection.setAllMatching(null);
									selection.handleSelectionChange(keys, index);
								}}
								onToggleExclude={(id) => {
									const next = new Set(selection.selection());
									if (next.has(id)) next.delete(id);
									else next.add(id);
									selection.handleSelectionChange(
										next,
										selection.lastClickedIndex(),
									);
								}}
								onSelectAll={selectAllGames}
								onColumnResize={handleColumnResize}
								onColumnReorder={handleColumnReorder}
								onActivate={handleActivate}
								onDeleteKey={deletion.handleDeleteKey}
								onCopyKey={clipboard.handleCopy}
								onPasteKey={clipboard.handlePaste}
								onRowContextMenu={handleGameContextMenu}
								transfer={transfers.transferSource()}
								onDragOver={(e) => {
									e.preventDefault();
									e.dataTransfer!.dropEffect = "copy";
								}}
								onDrop={transfers.handleGameDrop}
							/>
						</Show>
						<Show when={deletion.deleteTarget()}>
							{(target) => (
								<ConfirmDialog
									title="Delete games"
									message={
										<>
											Delete <strong>{target().length}</strong> game
											{target().length !== 1 ? "s" : ""} from{" "}
											<strong>{props.database.name}</strong>? This permanently
											removes them from the PGN file and cannot be undone.
										</>
									}
									confirmLabel="Delete"
									busy={deletion.deleting()}
									busyTitle="Deleting…"
									busyMessage={
										<>
											Removing <strong>{target().length}</strong> game
											{target().length !== 1 ? "s" : ""} from{" "}
											<strong>{props.database.name}</strong>...
										</>
									}
									danger
									onConfirm={deletion.handleConfirmDelete}
									onCancel={deletion.closeDeleteDialog}
								/>
							)}
						</Show>
						<Show when={clipboard.appClearTarget()}>
							<ConfirmDialog
								title="Clear app clipboard"
								message="This will permanently remove all games from the app clipboard. This cannot be undone."
								confirmLabel="Clear"
								busy={clipboard.clearing()}
								busyTitle="Clearing…"
								busyMessage="Emptying the app clipboard…"
								danger
								onConfirm={clipboard.handleConfirmClearAppClipboard}
								onCancel={clipboard.closeAppClearDialog}
							/>
						</Show>
						<Show when={clipboard.clipboardConflict()}>
							{(conflict) => (
								<ClipboardSourceDialog
									systemCount={conflict().systemCount}
									appCount={conflict().appCount}
									onSelect={clipboard.handlePasteSource}
									onClose={clipboard.closeClipboardConflict}
								/>
							)}
						</Show>
						<Show when={emptyContextMenu()}>
							{(menu) => (
								<DbEmptyContextMenu
									menu={menu()}
									writable={!isChessbase()}
									isAppClipboard={!!props.isAppClipboard}
									canPurge={
										props.database.kind === "chess_browser" &&
										!props.isAppClipboard
									}
									canTrack={trackers.canTrack()}
									totalCount={query.totalCount()}
									filterActive={query.filterActive()}
									onNewGame={handleCreate}
									onPaste={() => void clipboard.handlePaste()}
									onSelectAll={selectAllGames}
									onFilter={() => setFilterOpen(true)}
									onClearFilter={() => query.setActiveFilter({})}
									onImport={transfers.openImportPicker}
									onPurge={() => setPurgeOpen(true)}
									onTrackers={() => setTrackersOpen(true)}
									onClearAppClipboard={clipboard.handleClearAppClipboard}
									onProperties={() => setPropertiesOpen(true)}
									onClose={() => setEmptyContextMenu(null)}
								/>
							)}
						</Show>
						{/* Keyed: the items run after the menu has closed, when an
						    accessor could no longer be read. */}
						<Show when={gamesContextMenu()} keyed>
							{(menu) => (
								<DbGamesContextMenu
									menu={menu}
									count={selection.selectedCount()}
									deleted={!!query.findLoadedGame(menu.id)?.game.deleted}
									writable={!isChessbase()}
									isAppClipboard={!!props.isAppClipboard}
									restoreMode={selection.restoreMode()}
									canAnalyze={canAnalyze()}
									busy={deletion.deleting() || clipboard.moving()}
									onOpen={() => handleActivate(menu.id)}
									onCrosstable={() => openCrosstable(menu.id)}
									onCopy={() => void clipboard.handleCopy()}
									onAppend={() => void clipboard.handleAppendToAppClipboard()}
									onMoveToSystem={() => void clipboard.handleMoveToSystem()}
									onPaste={() => void clipboard.handlePaste()}
									onExport={transfers.openExportPicker}
									onAnalyze={openAnalyze}
									onDelete={() => void deletion.handleDelete()}
									onClose={() => setGamesContextMenu(null)}
								/>
							)}
						</Show>
						<Show when={purgeOpen()}>
							<PurgeDialog
								dbName={props.database.name}
								onConfirm={handlePurgeConfirm}
								onCancel={() => setPurgeOpen(false)}
							/>
						</Show>
						<Show when={analyzeOpen()}>
							<AnalyzeGamesDialog
								engines={globalConfig.config()?.engines ?? []}
								defaultDepth={globalConfig.config()?.maxDepth || 18}
								gameCount={selection.selectedCount()}
								busy={analyzeBusy()}
								error={analyzeError()}
								onConfirm={(engine, depth) => void startAnalysis(engine, depth)}
								onCancel={() => setAnalyzeOpen(false)}
							/>
						</Show>
						<Show when={propertiesOpen()}>
							<PropertiesDialog
								path={props.database.path}
								onClose={() => setPropertiesOpen(false)}
							/>
						</Show>
						<DbPickers
							importOpen={transfers.importPickerOpen()}
							exportOpen={transfers.exportPickerOpen()}
							excludePath={props.database.path}
							fallbackPath={loadLastOpenedDir()}
							onImportPick={transfers.handleImportPick}
							onImportClose={transfers.closeImportPicker}
							onExportPick={transfers.handleExportPick}
							onExportClose={transfers.closeExportPicker}
						/>
					</div>
					<StatusBar
						totalCount={query.totalCount()}
						filteredCount={query.totalCount()}
						selectedCount={selection.selectedCount()}
						filterActive={query.filterActive()}
						loading={query.loading()}
						filterLoading={query.filterLoading()}
					/>
				</div>
				<DbEntityTab
					active={activeTab() === "players"}
					loading={query.playersLoading()}
					entries={query.players()}
					onActivate={handleOpenPlayer}
					emptyMessage="No players found"
					countLabel="players"
					loadingLabel="Loading players…"
				/>
				<DbEntityTab
					active={activeTab() === "events"}
					loading={query.eventsLoading()}
					entries={query.events()}
					onActivate={handleOpenEvent}
					emptyMessage="No events found"
					showYears
					countLabel="events"
					loadingLabel="Loading events…"
				/>
			</Show>
			<Show when={trackersOpen()}>
				<DatabaseTrackersDialog
					path={props.database.path}
					name={props.database.name}
					trackers={trackers.trackers()}
					onChanged={() => void trackers.refresh()}
					onOpenSettings={() => {
						setTrackersOpen(false);
						setTrackersSettingsOpen(true);
					}}
					onClose={() => setTrackersOpen(false)}
				/>
			</Show>
			<Show when={trackersSettingsOpen()}>
				<SettingsModal
					initialTab="trackers"
					onClose={() => {
						setTrackersSettingsOpen(false);
						setTrackersOpen(true);
						void trackers.refresh();
					}}
				/>
			</Show>
		</div>
	);
}
