import { emit } from "@tauri-apps/api/event";
import { batch, createEffect, createMemo, createSignal, Show } from "solid-js";
import { useAction, useDispatch } from "../../actions";
import type {
	CommandError,
	ImportProgressDto,
	IngestReport,
} from "../../commands";
import {
	appendGamesToScratchpad,
	cancelImport,
	copyGamesPgn,
	deleteGames,
	extractError,
	filterGames,
	type GameTransferReport,
	importGameTransfer,
	inspectGameTransfer,
	listEvents,
	listGames,
	listPlayers,
	openDatabase,
	pasteFromClipboard,
	pgnDeleteGames,
	pgnListGames,
	readClipboardText,
	restoreGames,
} from "../../commands";
import {
	type GameTransferDestination,
	type GameTransferPayload,
	readGameTransfer,
} from "../../gameTransfer";
import {
	useColumnDefaults,
	useColumnWidths,
	usePersistedSort,
	useSelectionState,
	useTauriEvent,
} from "../../lib/composables";
import { acceptImportProgress } from "../../lib/importProgress";
import { showError, showSuccess } from "../../notify";
import type {
	EntityEntry,
	GameFilter,
	GameRecord,
	OpenDatabase,
	PgnParseError,
} from "../../types";
import { DEFAULT_COLUMNS } from "../../types";
import {
	applyColumnDefaults,
	hashString,
	loadActiveTab,
	loadColumnOrder,
	pluralize,
	saveActiveTab,
	saveColumnOrder,
	sortGames,
} from "../../utils";
import { openGameWindow } from "../../webview";
import { GameTransferDialog } from "../GameTransferDialog";
import { ClipboardPlusIcon, InfoIcon, NewGameIcon, PasteIcon } from "../icons";
import { PropertiesDialog } from "../PropertiesDialog";
import { ConfirmDialog } from "../ui/ConfirmDialog";
import { ContextMenu } from "../ui/ContextMenu";
import { LoadingState } from "../ui/LoadingState";
import { StatusBar } from "../ui/StatusBar";
import { StatusMessage } from "../ui/StatusMessage";
import type { ClipboardSource } from "./ClipboardSourceDialog";
import { ClipboardSourceDialog } from "./ClipboardSourceDialog";
import type { DatabaseTab } from "./DatabaseTabs";
import { DatabaseTabs } from "./DatabaseTabs";
import { ROW_HEIGHT } from "./DataTable";
import { EntityList } from "./EntityList";
import { FilterDialog } from "./FilterDialog";
import { GamesTable } from "./GamesTable";
import { GamesToolbar } from "./GamesToolbar";
import "./DatabasePane.css";

interface DatabasePaneProps {
	database: OpenDatabase;
	onClose: () => void;
}

function hasFilter(f: GameFilter): boolean {
	return Object.entries(f).some(([k, v]) => {
		if (k === "ignoreColors") return v === true;
		if (Array.isArray(v)) return v.length > 0;
		return v != null && v !== "" && !(typeof v === "number" && isNaN(v));
	});
}

export function DatabasePane(props: DatabasePaneProps) {
	let gamesTableAreaRef: HTMLDivElement | undefined;
	const [allGames, setAllGames] = createSignal<GameRecord[]>([]);
	const [filteredGames, setFilteredGames] = createSignal<GameRecord[]>([]);
	const [filterLoading, setFilterLoading] = createSignal(false);
	const [activeFilter, setActiveFilter] = createSignal<GameFilter>({});
	const [loadError, setLoadError] = createSignal<CommandError | null>(null);
	const [loading, setLoading] = createSignal(true);
	const { selection, lastClickedIndex, handleSelectionChange, clearSelection } =
		useSelectionState();
	const { sortState, handleSortChange } = usePersistedSort();
	const { columnWidths, handleColumnResize } = useColumnWidths();
	const { columnDefaults } = useColumnDefaults();
	const dispatch = useDispatch();
	const [columnOrder, setColumnOrder] = createSignal<string[] | null>(
		loadColumnOrder(),
	);
	const handleColumnReorder = (newOrder: string[]) => {
		setColumnOrder(newOrder);
		saveColumnOrder(newOrder);
	};
	const [filterOpen, setFilterOpen] = createSignal(false);
	const savedTab = loadActiveTab();
	const [activeTab, setActiveTab] = createSignal<DatabaseTab>(
		savedTab === "games" || savedTab === "players" || savedTab === "events"
			? savedTab
			: "games",
	);
	const [players, setPlayers] = createSignal<EntityEntry[]>([]);
	const [events, setEvents] = createSignal<EntityEntry[]>([]);
	const [playersLoading, setPlayersLoading] = createSignal(false);
	const [eventsLoading, setEventsLoading] = createSignal(false);
	const [pgnErrors, setPgnErrors] = createSignal<PgnParseError[]>([]);
	const [deleteTarget, setDeleteTarget] = createSignal<number[] | null>(null);
	const [deleting, setDeleting] = createSignal(false);
	const [clipboardConflict, setClipboardConflict] = createSignal<{
		systemCount: number;
		appCount: number;
	} | null>(null);
	const [clipboardOsText, setClipboardOsText] = createSignal<string>("");
	const [gameTransfer, setGameTransfer] = createSignal<{
		transfer: GameTransferPayload;
		destination: GameTransferDestination;
		state: "calculating" | "confirm" | "importing" | "cancelling" | "result";
		progress?: ImportProgressDto | null;
		reports?: GameTransferReport[] | null;
		error?: string | null;
	} | null>(null);
	const [emptyContextMenu, setEmptyContextMenu] = createSignal<{
		x: number;
		y: number;
	} | null>(null);
	const [propertiesOpen, setPropertiesOpen] = createSignal(false);

	const reportOpenError = (error: unknown) => {
		const commandError = extractError(error);
		setLoadError(commandError);
		void emit("database-open-failed", {
			path: props.database.path,
			code: commandError.code,
			message: commandError.message,
		}).catch(() => {});
	};

	const isPgn = () => props.database.kind === "pgn";

	const availableTabs = (): DatabaseTab[] =>
		isPgn() ? ["games"] : ["games", "players", "events"];

	let loadGeneration = 0;

	createEffect(() => {
		const gen = ++loadGeneration;
		const path = props.database.path;

		setLoading(true);
		setLoadError(null);
		setAllGames([]);
		setFilteredGames([]);
		clearSelection();
		setActiveFilter({});
		setActiveTab("games");
		setPlayers([]);
		setEvents([]);
		setPgnErrors([]);
		setPlayersLoading(true);
		setEventsLoading(true);

		void (async () => {
			try {
				if (isPgn()) {
					setPlayersLoading(false);
					setEventsLoading(false);
				} else {
					await openDatabase(path);
				}
				if (gen !== loadGeneration) return;

				const result = isPgn()
					? await pgnListGames(path)
					: await listGames(path);
				if (gen !== loadGeneration) return;
				if (isPgn() && "errors" in result) {
					batch(() => {
						setAllGames(result.games);
						setFilteredGames(result.games);
					});
					setPgnErrors(result.errors);
				} else {
					batch(() => {
						setAllGames(result as GameRecord[]);
						setFilteredGames(result as GameRecord[]);
					});
				}

				if (!isPgn()) {
					await Promise.all([
						listPlayers(path).then((entries) => {
							if (gen === loadGeneration) setPlayers(entries);
						}),
						listEvents(path).then((entries) => {
							if (gen === loadGeneration) setEvents(entries);
						}),
					]);
				}
			} catch (err) {
				if (gen === loadGeneration) reportOpenError(err);
			} finally {
				if (gen === loadGeneration) {
					setLoading(false);
					setPlayersLoading(false);
					setEventsLoading(false);
				}
			}
		})();
	});

	const refreshGames = async () => {
		const gen = loadGeneration;
		try {
			const result = isPgn()
				? await pgnListGames(props.database.path)
				: await listGames(props.database.path);
			if (gen !== loadGeneration) return;
			if (isPgn() && "errors" in result) {
				batch(() => {
					setAllGames(result.games);
					setPgnErrors(result.errors);
				});
			} else {
				setAllGames(result as GameRecord[]);
			}
			setLoadError(null);
		} catch (err) {
			if (gen === loadGeneration) reportOpenError(err);
		}
	};

	const refreshEntities = async () => {
		if (isPgn()) return;
		const gen = loadGeneration;
		const path = props.database.path;
		await Promise.all([
			listPlayers(path)
				.then((entries) => {
					if (gen === loadGeneration) setPlayers(entries);
				})
				.catch(() => {}),
			listEvents(path)
				.then((entries) => {
					if (gen === loadGeneration) setEvents(entries);
				})
				.catch(() => {}),
		]);
	};

	useTauriEvent<{ path?: string }>("games-changed", (payload) => {
		if (payload.path === props.database.path) {
			clearSelection();
			setDeleteTarget(null);
			refreshGames();
			refreshEntities();
		}
	});

	createEffect(() => {
		const filter = activeFilter();
		const games = allGames();
		const gen = loadGeneration;
		if (!hasFilter(filter)) {
			setFilteredGames(games);
			setFilterLoading(false);
			return;
		}
		setFilterLoading(true);
		filterGames(props.database.path, filter)
			.then((games) => {
				if (gen === loadGeneration) setFilteredGames(games);
			})
			.catch((err) => {
				if (gen === loadGeneration) {
					setFilteredGames(games);
					reportOpenError(err);
				}
			})
			.finally(() => {
				if (gen === loadGeneration) setFilterLoading(false);
			});
	});

	const derived = createMemo(() => {
		const sorted = sortGames(filteredGames(), sortState());
		return {
			filtered: filteredGames(),
			sorted,
			displayIds: sorted.map((g) => g.id),
			filterActive: hasFilter(activeFilter()),
		};
	});

	const sortedFilteredIds = () => derived().displayIds;
	const filterActive = () => derived().filterActive;

	const selectedGames = createMemo(() =>
		allGames().filter((g) => selection().has(g.id)),
	);

	const selectedAllDeleted = createMemo(() => {
		if (isPgn()) return false;
		const sel = selectedGames();
		return sel.length > 0 && sel.every((g) => g.deleted);
	});

	createEffect(() => {
		saveActiveTab(activeTab());
	});

	const handleActivate = (id: number) => {
		const game = allGames().find((g) => g.id === id);
		if (game?.deleted) return;
		const dbPath = encodeURIComponent(props.database.path);
		const format = isPgn() ? "&format=pgn" : "";
		const url = `/index.html?db=${dbPath}&game=${id}${format}`;
		const title = `Game #${id}`;
		const label = isPgn()
			? `game-pgn-${hashString(props.database.path)}-${id}`
			: `game-${id}`;
		openGameWindow(label, url, title);
	};

	const handleOpenPlayer = (player: EntityEntry) => {
		setActiveTab("games");
		setActiveFilter({ player: player.name });
	};

	const handleOpenEvent = (event: EntityEntry) => {
		setActiveTab("games");
		setActiveFilter({ event: event.name });
	};

	const handleDelete = () => {
		const selected = selectedGames();
		if (selected.length === 0) return;

		if (isPgn()) {
			setDeleteTarget(selected.map((g) => g.id));
			return;
		}

		const toDelete = selected.filter((g) => !g.deleted).map((g) => g.id);
		const toRestore = selectedAllDeleted() ? selected.map((g) => g.id) : [];

		setAllGames((prev) =>
			prev.map((g) => {
				if (toDelete.includes(g.id)) return { ...g, deleted: true };
				if (toRestore.includes(g.id)) return { ...g, deleted: false };
				return g;
			}),
		);

		const ops: { kind: "delete" | "restore"; promise: Promise<number> }[] = [];
		if (toDelete.length > 0) {
			ops.push({
				kind: "delete",
				promise: deleteGames(props.database.path, toDelete),
			});
		}
		if (toRestore.length > 0) {
			ops.push({
				kind: "restore",
				promise: restoreGames(props.database.path, toRestore),
			});
		}

		Promise.allSettled(ops.map((op) => op.promise)).then((results) => {
			const failed = results.some((r) => r.status === "rejected");
			if (failed) {
				showError("Operation failed", "Some changes could not be saved.");
				refreshGames();
				return;
			}
			for (let i = 0; i < results.length; i++) {
				const result = results[i];
				if (result.status !== "fulfilled") continue;
				const count = result.value;
				if (ops[i].kind === "delete" && count > 0) {
					showSuccess(
						"Deleted",
						`${count} ${pluralize(count, "game")} deleted.`,
					);
				} else if (ops[i].kind === "restore" && count > 0) {
					showSuccess(
						"Restored",
						`${count} ${pluralize(count, "game")} restored.`,
					);
				}
			}
		});
	};

	const handleConfirmDelete = async () => {
		const ids = deleteTarget();
		if (!ids || ids.length === 0) return;
		setDeleting(true);
		try {
			const count = await pgnDeleteGames(props.database.path, ids);
			setDeleteTarget(null);
			clearSelection();
			await refreshGames();
			showSuccess(
				"Deleted",
				`${count} ${pluralize(count, "game")} deleted from the PGN file.`,
			);
		} catch (e) {
			showError("Delete failed", extractError(e).message);
			setDeleteTarget(null);
			await refreshGames();
		} finally {
			setDeleting(false);
		}
	};

	const handleCopy = async () => {
		const ids = [...selection()];
		if (ids.length === 0) return;
		try {
			const result = await copyGamesPgn(
				props.database.path,
				isPgn() ? "pgn" : "chess_browser",
				ids,
			);
			if (result.count === 0) {
				showError("Nothing to copy", "No copyable games are selected.");
				return;
			}
			if (result.destination === "system") {
				showSuccess(
					"Copied",
					`${result.count} ${pluralize(result.count, "game")} copied to the clipboard.`,
				);
			} else {
				showSuccess(
					"Copied to app clipboard",
					`${result.count} ${pluralize(result.count, "game")} copied to the app clipboard, because the system clipboard could not hold them.`,
				);
			}
		} catch (e) {
			showError("Copy failed", extractError(e).message);
		}
	};

	const handleAppendToScratch = async () => {
		const ids = [...selection()];
		if (ids.length === 0) return;
		try {
			const count = await appendGamesToScratchpad(
				props.database.path,
				isPgn() ? "pgn" : "chess_browser",
				ids,
			);
			if (count === 0) {
				showError("Nothing to append", "No appendable games are selected.");
				return;
			}
			showSuccess(
				"Appended to app scratch",
				`${count} ${pluralize(count, "game")} appended to the app scratch.`,
			);
		} catch (e) {
			showError("Append failed", extractError(e).message);
		}
	};

	const showIngestReport = (report: IngestReport) => {
		const parts: string[] = [];
		if (report.gamesAdded > 0) parts.push(`${report.gamesAdded} added`);
		if (report.gamesRestored > 0)
			parts.push(`${report.gamesRestored} restored`);
		if (report.gamesSkipped > 0) parts.push(`${report.gamesSkipped} skipped`);
		if (report.errors.length > 0)
			parts.push(
				`${report.errors.length} error${report.errors.length !== 1 ? "s" : ""}`,
			);
		const summary = parts.length > 0 ? parts.join(", ") : "Nothing was pasted";
		if (report.errors.length > 0) {
			showError("Paste incomplete", `${summary}.`);
		} else {
			showSuccess("Paste complete", `${summary}.`);
		}
	};

	const handlePaste = async () => {
		let osText: string;
		try {
			osText = await readClipboardText();
		} catch {
			osText = "";
		}
		try {
			const result = await pasteFromClipboard(
				props.database.path,
				isPgn() ? "pgn" : "chess_browser",
				osText,
			);
			if (result.status === "empty") {
				showError(
					"Nothing to paste",
					"Neither the system clipboard nor the app clipboard contains any PGN text.",
				);
				return;
			}
			if (result.status === "conflict") {
				const sources = result.sources!;
				setClipboardOsText(osText);
				setClipboardConflict({
					systemCount: sources.system.count,
					appCount: sources.app.count,
				});
				return;
			}
			if (result.report) {
				showIngestReport(result.report);
			}
		} catch (e) {
			showError("Paste failed", extractError(e).message);
		}
	};

	const handlePasteSource = async (source: ClipboardSource) => {
		const sources =
			source === "system"
				? [
						{
							sourceKind: "clipboard" as const,
							sourcePath: "",
							sourcePane: "system" as const,
							sourceIds: [],
							allGames: true,
							sourceName: "System clipboard",
							count: clipboardConflict()!.systemCount,
						},
					]
				: source === "app"
					? [
							{
								sourceKind: "clipboard" as const,
								sourcePath: "",
								sourcePane: "scratch" as const,
								sourceIds: [],
								allGames: true,
								sourceName: "App clipboard",
								count: clipboardConflict()!.appCount,
							},
						]
					: [
							{
								sourceKind: "clipboard" as const,
								sourcePath: "",
								sourcePane: "system" as const,
								sourceIds: [],
								allGames: true,
								sourceName: "System clipboard",
								count: clipboardConflict()!.systemCount,
							},
							{
								sourceKind: "clipboard" as const,
								sourcePath: "",
								sourcePane: "scratch" as const,
								sourceIds: [],
								allGames: true,
								sourceName: "App clipboard",
								count: clipboardConflict()!.appCount,
							},
						];
		setClipboardConflict(null);
		setGameTransfer({
			transfer: { version: 1, sources },
			destination: {
				kind: isPgn() ? "pgn" : "chess_browser",
				path: props.database.path,
				pane: null,
				name: props.database.name,
			},
			state: "confirm",
			reports: null,
			error: null,
		});
	};

	const handlePasteSystem = async () => {
		await handlePaste();
	};

	const handlePasteScratch = async () => {
		await handlePaste();
	};

	const transferSource = (): GameTransferPayload => ({
		version: 1,
		sources: [
			{
				sourceKind: isPgn() ? "pgn" : "chess_browser",
				sourcePath: props.database.path,
				sourcePane: null,
				sourceIds: [...selection()],
				allGames: false,
				sourceName: props.database.name,
				count: selection().size,
			},
		],
	});

	const handleGameDrop = async (e: DragEvent) => {
		const source = readGameTransfer(e);
		if (
			!source ||
			source.sources.some(
				(s) =>
					s.sourcePath === props.database.path &&
					s.sourceKind === (isPgn() ? "pgn" : "chess_browser"),
			)
		)
			return;
		e.preventDefault();
		const destination = {
			kind: (isPgn() ? "pgn" : "chess_browser") as "pgn" | "chess_browser",
			path: props.database.path,
			pane: null,
			name: props.database.name,
		};
		setGameTransfer({
			transfer: source,
			destination,
			state: "calculating",
			reports: null,
			error: null,
		});
		try {
			const inspected = await inspectGameTransfer(
				source.sources.map((item) => ({
					sourceKind: item.sourceKind,
					sourcePath: item.sourcePath,
					sourcePane: item.sourcePane,
					sourceIds: item.sourceIds,
					allGames: item.allGames,
					sourceName: item.sourceName,
				})),
			);
			const current = gameTransfer();
			if (!current || current.state !== "calculating") {
				setGameTransfer(null);
				return;
			}
			const transfer = {
				...source,
				sources: source.sources.map((item, index) => ({
					...item,
					sourceIds: inspected[index].sourceIds,
					count: inspected[index].count,
				})),
			};
			setGameTransfer({
				transfer,
				destination,
				state: "confirm",
				reports: null,
				error: null,
			});
		} catch (error) {
			showError("Import unavailable", extractError(error).message);
		}
	};

	const handleEmptyContextMenu = (e: MouseEvent) => {
		if ((e.target as HTMLElement).closest(".data-table__row")) return;
		e.preventDefault();
		setEmptyContextMenu({ x: e.clientX, y: e.clientY });
	};

	const confirmGameTransfer = async () => {
		const transfer = gameTransfer();
		if (!transfer) return;
		setGameTransfer({
			...transfer,
			state: "importing",
			error: null,
			progress: null,
		});
		try {
			const reports = await importGameTransfer(
				transfer.transfer.sources.map((source) => ({
					sourceKind: source.sourceKind,
					sourcePath: source.sourcePath,
					sourcePane: source.sourcePane,
					sourceIds: source.sourceIds,
					allGames: source.allGames,
					sourceName: source.sourceName,
				})),
				transfer.destination.kind,
				transfer.destination.path,
				transfer.destination.pane,
				(progress) =>
					setGameTransfer((current) =>
						current
							? {
									...current,
									progress: acceptImportProgress(current.progress, progress),
								}
							: current,
					),
			);
			await refreshGames();
			await refreshEntities();
			setGameTransfer({ ...transfer, state: "result", reports });
		} catch (e) {
			if (gameTransfer()?.state === "cancelling") {
				setGameTransfer(null);
				showSuccess(
					"Import cancelled",
					"The import was stopped. The database is in a consistent state.",
				);
				return;
			}
			setGameTransfer({
				...transfer,
				state: "result",
				error: extractError(e).message,
			});
		}
	};

	const handleTransferAbort = async () => {
		setGameTransfer((current) =>
			current ? { ...current, state: "cancelling" } : current,
		);
		cancelImport();
	};

	const handleCreate = () => {
		const dbPath = encodeURIComponent(props.database.path);
		const format = isPgn() ? "&format=pgn" : "";
		const url = `/index.html?db=${dbPath}&new=1${format}`;
		const label = `game-new-${hashString(props.database.path)}-${Date.now()}`;
		openGameWindow(label, url, "New game");
	};
	const focusGames = () => {
		setActiveTab("games");
		requestAnimationFrame(() => {
			const scroll = gamesTableAreaRef?.querySelector<HTMLElement>(
				".data-table__scroll",
			);
			if (!scroll) return;
			scroll.focus();
			const ids = sortedFilteredIds();
			if (ids.length === 0) return;
			const index = Math.min(
				Math.max(Math.floor(scroll.scrollTop / ROW_HEIGHT), 0),
				ids.length - 1,
			);
			handleSelectionChange(new Set([ids[index]]), index);
		});
	};

	useAction({ id: "db.focus-games", run: focusGames });
	useAction({
		id: "db.toggle-filter",
		run: () => setFilterOpen((prev) => !prev),
	});
	useAction({ id: "db.clear-filter", run: () => setActiveFilter({}) });
	useAction({ id: "db.new-game", run: handleCreate });
	useAction({ id: "db.append-to-scratch", run: handleAppendToScratch });
	useAction({ id: "db.delete-games", run: handleDelete });

	const columns = () => {
		const withDefaults = applyColumnDefaults(DEFAULT_COLUMNS, columnDefaults());
		const visible = withDefaults
			.filter((c) => c.visible)
			.map((c) => ({
				...c,
				width: columnWidths()[c.key] ?? c.width,
			}));
		const order = columnOrder();
		if (!order) return visible;
		const orderSet = new Set(order);
		const sorted = visible
			.filter((c) => orderSet.has(c.key))
			.sort((a, b) => order.indexOf(a.key) - order.indexOf(b.key));
		const remaining = visible.filter((c) => !orderSet.has(c.key));
		return [...sorted, ...remaining];
	};

	return (
		<div class="database-pane">
			<DatabaseTabs
				value={activeTab()}
				onChange={setActiveTab}
				availableTabs={availableTabs()}
			/>
			<Show when={pgnErrors().length > 0}>
				<StatusMessage
					variant="warning"
					class="status-message--standalone"
					onDismiss={() => setPgnErrors([])}
					dismissLabel="Dismiss"
				>
					{pgnErrors().length} game{pgnErrors().length !== 1 ? "s" : ""} could
					not be parsed and {pgnErrors().length !== 1 ? "are" : "is"} not shown.
				</StatusMessage>
			</Show>
			<Show when={loadError()}>
				{(err) => (
					<StatusMessage
						variant="danger"
						class="status-message--standalone"
						title={
							err().code === "incompatible_version"
								? "Incompatible database"
								: "Could not open database"
						}
						onDismiss={props.onClose}
						dismissLabel="Close"
					>
						{err().message}
					</StatusMessage>
				)}
			</Show>
			<Show when={!loadError()}>
				<div
					class="database-pane__tab-content"
					classList={{
						"database-pane__tab-content--active": activeTab() === "games",
					}}
				>
					<GamesToolbar
						dispatch={dispatch}
						filterOpen={filterOpen()}
						filterActive={filterActive()}
						selectionCount={selection().size}
						restoreMode={selectedAllDeleted()}
						deleting={deleting()}
						showFilter={!isPgn()}
						showCreateGame={true}
						showDelete={true}
					/>
					<Show when={filterOpen()}>
						<FilterDialog
							initialFilter={activeFilter()}
							onClose={() => setFilterOpen(false)}
							onApply={(filter) => setActiveFilter(filter)}
						/>
					</Show>
					<div
						class="database-pane__table-area"
						ref={gamesTableAreaRef}
						onContextMenu={handleEmptyContextMenu}
					>
						<Show when={loading()}>
							<LoadingState label="Loading games..." />
						</Show>
						<Show when={!loading() && filterLoading()}>
							<LoadingState label="Filtering games..." />
						</Show>
						<Show when={!loading() && !filterLoading()}>
							<GamesTable
								allGames={allGames()}
								displayIds={sortedFilteredIds()}
								selection={selection()}
								columns={columns()}
								sortState={sortState()}
								lastClickedIndex={lastClickedIndex()}
								onSortChange={handleSortChange}
								onSelectionChange={handleSelectionChange}
								onColumnResize={handleColumnResize}
								onColumnReorder={handleColumnReorder}
								onActivate={handleActivate}
								onDeleteKey={handleDelete}
								onCopyKey={handleCopy}
								onPasteKey={handlePaste}
								transfer={transferSource()}
								onDragOver={(e) => {
									e.preventDefault();
									e.dataTransfer!.dropEffect = "copy";
								}}
								onDrop={handleGameDrop}
							/>
						</Show>
						<Show when={gameTransfer()}>
							{(transfer) => (
								<GameTransferDialog
									transfer={transfer().transfer}
									destination={transfer().destination}
									state={transfer().state}
									reports={transfer().reports}
									error={transfer().error}
									progress={transfer().progress ?? undefined}
									onConfirm={confirmGameTransfer}
									onClose={() => setGameTransfer(null)}
									onAbort={handleTransferAbort}
								/>
							)}
						</Show>
						<Show when={deleteTarget()}>
							<ConfirmDialog
								title="Delete games"
								message={
									<>
										Delete <strong>{deleteTarget()!.length}</strong> game
										{deleteTarget()!.length !== 1 ? "s" : ""} from{" "}
										<strong>{props.database.name}</strong>? This permanently
										removes them from the PGN file and cannot be undone.
									</>
								}
								confirmLabel="Delete"
								busy={deleting()}
								busyTitle="Deleting..."
								busyMessage={
									<>
										Removing <strong>{deleteTarget()!.length}</strong> game
										{deleteTarget()!.length !== 1 ? "s" : ""} from{" "}
										<strong>{props.database.name}</strong>...
									</>
								}
								danger
								onConfirm={handleConfirmDelete}
								onCancel={() => setDeleteTarget(null)}
							/>
						</Show>
						<Show when={clipboardConflict()}>
							<ClipboardSourceDialog
								systemCount={clipboardConflict()!.systemCount}
								appCount={clipboardConflict()!.appCount}
								onSelect={handlePasteSource}
								onClose={() => setClipboardConflict(null)}
							/>
						</Show>
						<Show when={emptyContextMenu()}>
							{(menu) => (
								<ContextMenu
									x={menu().x}
									y={menu().y}
									onClose={() => setEmptyContextMenu(null)}
								>
									<button
										type="button"
										class="context-menu__item"
										onClick={() => {
											setEmptyContextMenu(null);
											dispatch("db.new-game");
										}}
									>
										<span class="context-menu__item-icon">
											<NewGameIcon size={14} />
										</span>
										<span class="context-menu__item-label">New game</span>
									</button>
									<button
										type="button"
										class="context-menu__item"
										onClick={() => {
											setEmptyContextMenu(null);
											dispatch("table.paste");
										}}
									>
										<span class="context-menu__item-icon">
											<PasteIcon size={14} />
										</span>
										<span class="context-menu__item-label">
											Paste from system clipboard
										</span>
									</button>
									<button
										type="button"
										class="context-menu__item"
										onClick={() => {
											setEmptyContextMenu(null);
											dispatch("table.paste");
										}}
									>
										<span class="context-menu__item-icon">
											<ClipboardPlusIcon size={14} />
										</span>
										<span class="context-menu__item-label">
											Paste from app scratch
										</span>
									</button>
									<button
										type="button"
										class="context-menu__item"
										onClick={() => {
											setEmptyContextMenu(null);
											setPropertiesOpen(true);
										}}
									>
										<span class="context-menu__item-icon">
											<InfoIcon size={14} />
										</span>
										<span class="context-menu__item-label">
											Database properties
										</span>
									</button>
								</ContextMenu>
							)}
						</Show>
						<Show when={propertiesOpen()}>
							<PropertiesDialog
								path={props.database.path}
								onClose={() => setPropertiesOpen(false)}
							/>
						</Show>
					</div>
					<StatusBar
						totalCount={allGames().length}
						filteredCount={derived().filtered.length}
						selectedCount={selection().size}
						filterActive={filterActive()}
						loading={loading()}
						filterLoading={filterLoading()}
					/>
				</div>
				<Show when={availableTabs().includes("players")}>
					<div
						class="database-pane__tab-content"
						classList={{
							"database-pane__tab-content--active": activeTab() === "players",
						}}
					>
						<Show
							when={playersLoading()}
							fallback={
								<EntityList
									entries={players()}
									onActivate={handleOpenPlayer}
									emptyMessage="No players found"
									countLabel="players"
								/>
							}
						>
							<LoadingState label="Loading players..." />
						</Show>
					</div>
				</Show>
				<Show when={availableTabs().includes("events")}>
					<div
						class="database-pane__tab-content"
						classList={{
							"database-pane__tab-content--active": activeTab() === "events",
						}}
					>
						<Show
							when={eventsLoading()}
							fallback={
								<EntityList
									entries={events()}
									onActivate={handleOpenEvent}
									emptyMessage="No events found"
									showYears
									countLabel="events"
								/>
							}
						>
							<LoadingState label="Loading events..." />
						</Show>
					</div>
				</Show>
			</Show>
		</div>
	);
}
