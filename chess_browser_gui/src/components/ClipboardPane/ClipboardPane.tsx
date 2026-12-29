import {
	createEffect,
	createMemo,
	createSignal,
	onCleanup,
	onMount,
	Show,
} from "solid-js";
import { useAction, useDispatch } from "../../actions";
import { events } from "../../bindings";
import type {
	ClipboardDb,
	ClipboardPaneKind,
	ClipboardSource,
	CommandError,
	GameRecord,
} from "../../commands";
import {
	clipboardDeleteGames,
	clipboardMoveGames,
	clipboardSystemList,
	extractError,
	getAppClipboardPath,
	readClipboardText,
} from "../../commands";
import {
	applyColumnOrder,
	useColumnDefaults,
	useColumnOrder,
	useColumnWidths,
	usePersistedSort,
	useSelectionState,
	useTauriEvent,
} from "../../lib/composables";
import {
	isExternalFileDrop,
	runExternalDropTask,
	snapshotExternalDrop,
} from "../../lib/externalDrop";
import { runGameTransferTask } from "../../lib/gameTransferTasks";
import { showError, showSuccess } from "../../notify";
import { useConfig } from "../../stores/configStore";
import { toolbarIconSize } from "../../uiPreferences";
import {
	applyColumnDefaults,
	loadClipboardPane,
	pluralize,
	saveClipboardPane,
	sortGames,
} from "../../utils";
import { openNewGameWindow, openStoredGameWindow } from "../../webview";
import { DatabasePane } from "../DatabasePane/DatabasePane";
import { DEFAULT_COLUMNS, GamesTable } from "../GamesTable";
import { DeleteIcon, MoveIcon, NewGameIcon, OpenGameIcon } from "../icons";
import { ConfirmDialog } from "../ui/ConfirmDialog";
import { IconButton } from "../ui/IconButton";
import { LoadingState } from "../ui/LoadingState";
import { StatusBar } from "../ui/StatusBar";
import { StatusMessage } from "../ui/StatusMessage";
import { TabsBar } from "../ui/TabsBar";
import { Toolbar } from "../ui/Toolbar";
import "./ClipboardPane.css";
import { type GameTransferPayload, readGameTransfer } from "../../gameTransfer";
import { SystemClipboardContextMenu } from "./SystemClipboardContextMenu";

export function ClipboardPane() {
	const [db, setDb] = createSignal<ClipboardDb | null>(null);
	const [appClipboardPath, setAppClipboardPath] = createSignal<string | null>(
		null,
	);
	const savedPane = loadClipboardPane();
	const [activePane, setActivePane] = createSignal<ClipboardPaneKind>(
		savedPane === "system" || savedPane === "app" ? savedPane : "system",
	);
	const [loading, setLoading] = createSignal(true);
	const [loadError, setLoadError] = createSignal<CommandError | null>(null);
	const { selection, lastClickedIndex, handleSelectionChange, clearSelection } =
		useSelectionState();
	const { sortState, handleSortChange } = usePersistedSort();
	const { columnWidths, handleColumnResize } = useColumnWidths();
	const { columnDefaults } = useColumnDefaults(useConfig().config);
	const { columnOrder, handleColumnReorder } = useColumnOrder();
	const dispatch = useDispatch();
	const [deleteTarget, setDeleteTarget] = createSignal<number[] | null>(null);
	const [deleting, setDeleting] = createSignal(false);
	const [moving, setMoving] = createSignal(false);
	const [transferPending, setTransferPending] = createSignal(false);
	/** Open system-tab menu; `id` is the right-clicked game, absent on the
	 * empty area. */
	const [contextMenu, setContextMenu] = createSignal<{
		x: number;
		y: number;
		id?: number;
	} | null>(null);

	let refreshGen = 0;
	let lastSystemText = "";

	async function refresh() {
		const gen = ++refreshGen;
		try {
			// App pane is now a regular PGN via DatabasePane; only system pane needs clipboard fetch
			if (activePane() === "system") {
				const system = await clipboardSystemList();
				if (gen !== refreshGen) return;
				setDb({
					system,
					app: { status: "empty", games: [], errors: [], error: null },
				});
			} else {
				// Keep db for app minimal; DatabasePane will load via pgnQuery
				if (gen === refreshGen && !db()) {
					setDb({
						system: { status: "empty", games: [], errors: [], error: null },
						app: { status: "empty", games: [], errors: [], error: null },
					});
				}
			}
			setLoadError(null);
			if (activePane() === "system") {
				try {
					lastSystemText = await readClipboardText();
				} catch {
					// ignore
				}
			}
		} catch (e) {
			if (gen === refreshGen) setLoadError(extractError(e));
		} finally {
			if (gen === refreshGen) setLoading(false);
		}
	}

	async function checkSystemClipboard() {
		if (activePane() !== "system") return;
		try {
			const text = await readClipboardText();
			if (text !== lastSystemText) {
				lastSystemText = text;
				await refresh();
			}
		} catch {
			// ignore
		}
	}

	useTauriEvent(events.clipboardChanged, () => void refresh());

	useTauriEvent(events.gamesChanged, () => void refresh());

	onMount(() => {
		void refresh();
		void getAppClipboardPath()
			.then((p) => setAppClipboardPath(p))
			.catch(() => {});
	});

	createEffect(() => {
		const handleFocus = () => void checkSystemClipboard();
		window.addEventListener("focus", handleFocus);
		document.addEventListener("visibilitychange", handleFocus);

		onCleanup(() => {
			window.removeEventListener("focus", handleFocus);
			document.removeEventListener("visibilitychange", handleFocus);
		});
	});

	createEffect(() => {
		if (activePane() === "system") {
			void checkSystemClipboard();
		}
	});

	const source = createMemo<ClipboardSource | null>(
		() => db()?.[activePane()] ?? null,
	);
	const allGames = createMemo<GameRecord[]>(() => source()?.games ?? []);
	const parseErrors = createMemo(() => source()?.errors ?? []);

	const sortedIds = createMemo(() =>
		sortGames(allGames(), sortState()).map((g) => g.id),
	);

	const selectedCount = () => selection().size;

	const handlePaneChange = (pane: string) => {
		setActivePane(pane as ClipboardPaneKind);
		clearSelection();
		setDeleteTarget(null);
		setContextMenu(null);
	};

	const handleEmptyContextMenu = (e: MouseEvent) => {
		if ((e.target as HTMLElement).closest(".data-table__row")) return;
		e.preventDefault();
		setContextMenu({ x: e.clientX, y: e.clientY });
	};

	createEffect(() => {
		saveClipboardPane(activePane());
	});

	const handleActivate = (id: number) => {
		openStoredGameWindow({ kind: "clipboard", pane: activePane(), gameId: id });
	};

	const handleNewGame = () => {
		openNewGameWindow({ kind: "clipboard", pane: activePane() });
	};

	const transferSource = (): GameTransferPayload => ({
		version: 1,
		sources: [
			{
				sourceKind: "clipboard",
				sourcePath: "",
				sourcePane: activePane(),
				sourceIds: [...selection()],
				allGames: false,
				sourceName: CLIPBOARD_PANE_LABELS[activePane()],
				count: selection().size,
			},
		],
	});

	const handleGameDrop = async (e: DragEvent) => {
		const source = readGameTransfer(e);
		if (source) {
			if (
				source.sources.some(
					(s) => s.sourceKind === "clipboard" && s.sourcePane === activePane(),
				)
			)
				return;
			e.preventDefault();
			await runGameTransferTask({
				sources: source.sources,
				destinationKind: "clipboard",
				destinationPath: "",
				destinationPane: activePane(),
				destinationName: CLIPBOARD_PANE_LABELS[activePane()],
				begin: () => {
					if (transferPending()) return false;
					setTransferPending(true);
					return true;
				},
				end: () => setTransferPending(false),
			});
			return;
		}
		if (isExternalFileDrop(e)) {
			e.preventDefault();
			await runExternalDropTask(snapshotExternalDrop(e), {
				destination: {
					kind: "clipboard",
					path: "",
					pane: activePane(),
					name: CLIPBOARD_PANE_LABELS[activePane()],
				},
				begin: () => {
					if (transferPending()) return false;
					setTransferPending(true);
					return true;
				},
				end: () => setTransferPending(false),
			});
		}
	};

	const handleMove = async () => {
		const pane = activePane();
		const ids = [...selection()];
		if (ids.length === 0 || moving()) return;
		const target = pane === "system" ? "app" : "system";
		setMoving(true);
		try {
			const result = await clipboardMoveGames(pane, ids);
			if (result.writeBackFailed) {
				showError(
					"Move incomplete",
					pane === "system"
						? `${result.moved} ${pluralize(result.moved, "game")} copied to the app clipboard, but the system clipboard could not be rewritten. Nothing was lost.`
						: `${result.moved} ${pluralize(result.moved, "game")} could not be moved to the system clipboard, so they were left in the app clipboard.`,
				);
			} else {
				showSuccess(
					"Move",
					`${result.moved} ${pluralize(result.moved, "game")} moved to ${CLIPBOARD_PANE_LABELS[target]}.`,
				);
			}
			clearSelection();
			setDeleteTarget(null);
			await refresh();
		} catch (e) {
			showError("Move failed", extractError(e).message);
		} finally {
			setMoving(false);
		}
	};

	const handleDelete = () => {
		const games = allGames();
		const ids = games.filter((g) => selection().has(g.id)).map((g) => g.id);
		if (ids.length === 0) return;
		setDeleteTarget(ids);
	};

	const handleConfirmDelete = async () => {
		const pane = activePane();
		const ids = deleteTarget();
		if (!ids || ids.length === 0 || deleting()) return;
		setDeleting(true);
		try {
			const count = await clipboardDeleteGames(pane, ids);
			setDeleteTarget(null);
			clearSelection();
			showSuccess(
				"Deleted",
				`${count} ${pluralize(count, "game")} removed from ${CLIPBOARD_PANE_LABELS[pane]}.`,
			);
			await refresh();
		} catch (e) {
			showError("Delete failed", extractError(e).message);
			setDeleteTarget(null);
			await refresh();
		} finally {
			setDeleting(false);
		}
	};

	useAction({ id: "game.new-game", run: handleNewGame });
	useAction({
		id: "clipboard.move-games",
		when: () => activePane() === "system",
		run: handleMove,
	});
	useAction({
		id: "clipboard.delete-games",
		when: () => activePane() === "system",
		run: handleDelete,
	});

	const columns = () =>
		applyColumnOrder(
			applyColumnDefaults(DEFAULT_COLUMNS, columnDefaults())
				.filter((c) => c.visible)
				.map((c) => ({ ...c, width: columnWidths()[c.key] ?? c.width })),
			columnOrder(),
		);

	const statusText = () => {
		const s = source();
		if (!s || loading()) return null;
		switch (s.status) {
			case "empty":
				return "The clipboard is empty. Copy PGN text anywhere, or create a new game.";
			case "no_games":
				return "The clipboard contains text but no PGN games were found.";
			case "parse_error": {
				const count = parseErrors().length;
				return `${count} ${pluralize(count, "game")} could not be parsed and ${count !== 1 ? "are" : "is"} not shown.`;
			}
			default:
				return null;
		}
	};

	return (
		<div class="clipboard-pane">
			<TabsBar
				value={activePane()}
				onChange={handlePaneChange}
				tabs={(["system", "app"] as const).map((id) => ({
					id,
					label: CLIPBOARD_PANE_LABELS[id],
				}))}
			/>
			<Show when={activePane() === "app"}>
				<Show
					when={appClipboardPath()}
					fallback={<LoadingState label="Loading app clipboard…" />}
				>
					{(path) => (
						<DatabasePane
							database={{
								path: path(),
								name: CLIPBOARD_PANE_LABELS.app,
								kind: "pgn",
							}}
							onClose={() => setActivePane("system")}
							isAppClipboard
						/>
					)}
				</Show>
			</Show>
			<Show when={activePane() === "system"}>
				<Toolbar class="clipboard-pane__toolbar">
					<div class="games-toolbar__actions">
						<IconButton
							onClick={() => dispatch("game.new-game")}
							title="New game"
							aria-label="New game"
						>
							<NewGameIcon size={toolbarIconSize(20)} />
						</IconButton>
						<IconButton
							disabled={selectedCount() === 0}
							onClick={() => dispatch("table.activate")}
							title="Open selected game"
							aria-label="Open selected game"
						>
							<OpenGameIcon size={toolbarIconSize(20)} />
						</IconButton>
						<IconButton
							disabled={selectedCount() === 0 || moving()}
							onClick={() => dispatch("clipboard.move-games")}
							title="Move selected games to the app clipboard"
							aria-label="Move selected games to the app clipboard"
						>
							<MoveIcon size={toolbarIconSize(20)} />
						</IconButton>
						<IconButton
							variant="danger"
							disabled={selectedCount() === 0 || deleting()}
							onClick={() => dispatch("clipboard.delete-games")}
							title="Delete selected games"
							aria-label="Delete selected games"
						>
							<DeleteIcon size={toolbarIconSize(20)} />
						</IconButton>
					</div>
				</Toolbar>
				<Show when={loadError()}>
					{(err) => (
						<StatusMessage
							variant="danger"
							class="status-message--standalone"
							title="Failed to load the clipboard"
						>
							{err().message}
						</StatusMessage>
					)}
				</Show>
				<Show when={!loadError()}>
					<Show when={statusText()}>
						<StatusMessage
							variant={parseErrors().length > 0 ? "warning" : "info"}
							class="status-message--standalone"
						>
							{statusText()}
						</StatusMessage>
					</Show>
					<div
						class="clipboard-pane__table-area"
						onContextMenu={handleEmptyContextMenu}
					>
						<Show when={loading()}>
							<LoadingState label="Loading clipboard…" />
						</Show>
						<Show when={!loading()}>
							<GamesTable
								allGames={allGames()}
								displayIds={sortedIds()}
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
								onCopyKey={() => {}}
								onPasteKey={() => {}}
								onRowContextMenu={(id, e) =>
									setContextMenu({ x: e.clientX, y: e.clientY, id })
								}
								transfer={transferSource()}
								onDragOver={(e) => {
									e.preventDefault();
									e.dataTransfer!.dropEffect = "copy";
								}}
								onDrop={handleGameDrop}
							/>
						</Show>
						{/* Keyed: the items run after the menu has closed, when an
						    accessor could no longer be read. */}
						<Show when={contextMenu()} keyed>
							{(menu) => (
								<SystemClipboardContextMenu
									menu={menu}
									count={menu.id === undefined ? 0 : selectedCount()}
									totalCount={allGames().length}
									busy={moving() || deleting()}
									onOpen={() => {
										if (menu.id !== undefined) handleActivate(menu.id);
									}}
									onMove={() => void handleMove()}
									onDelete={handleDelete}
									onNewGame={handleNewGame}
									onSelectAll={() =>
										handleSelectionChange(new Set(sortedIds()), null)
									}
									onRefresh={() => void refresh()}
									onClose={() => setContextMenu(null)}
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
										<strong>{CLIPBOARD_PANE_LABELS[activePane()]}</strong>? This
										permanently removes them and cannot be undone.
									</>
								}
								confirmLabel="Delete"
								busy={deleting()}
								busyTitle="Deleting…"
								busyMessage={
									<>
										Removing <strong>{deleteTarget()!.length}</strong> game
										{deleteTarget()!.length !== 1 ? "s" : ""} from{" "}
										<strong>{CLIPBOARD_PANE_LABELS[activePane()]}</strong>…
									</>
								}
								danger
								onConfirm={handleConfirmDelete}
								onCancel={() => setDeleteTarget(null)}
							/>
						</Show>
					</div>
					<StatusBar
						totalCount={allGames().length}
						filteredCount={allGames().length}
						selectedCount={selectedCount()}
						filterActive={false}
						loading={loading()}
					/>
				</Show>
			</Show>
		</div>
	);
}
export const CLIPBOARD_PANE_LABELS: Record<ClipboardPaneKind, string> = {
	system: "System clipboard",
	app: "App clipboard",
};
