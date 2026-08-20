import {
	createEffect,
	createMemo,
	createSignal,
	onCleanup,
	onMount,
	Show,
} from "solid-js";
import type { CommandError, ImportProgressDto } from "../../commands";
import {
	clearScratchpad,
	clipboardDeleteGames,
	clipboardList,
	clipboardMoveGames,
	extractError,
	type GameTransferReport,
	importGameTransfer,
	inspectGameTransfer,
	readClipboardText,
	cancelImport,
} from "../../commands";
import {
	useColumnDefaults,
	useColumnWidths,
	usePersistedSort,
	useSelectionState,
	useTauriEvent,
} from "../../lib/composables";
import { acceptImportProgress } from "../../lib/importProgress";
import { showError, showSuccess } from "../../notify";
import { useDispatch, useAction } from "../../actions";
import type {
	ClipboardDb,
	ClipboardPaneKind,
	ClipboardSource,
	GameRecord,
} from "../../types";
import { CLIPBOARD_PANE_LABELS, DEFAULT_COLUMNS } from "../../types";
import { toolbarIconSize } from "../../uiPreferences";
import {
	applyColumnDefaults,
	loadClipboardPane,
	loadColumnOrder,
	pluralize,
	saveClipboardPane,
	saveColumnOrder,
	sortGames,
} from "../../utils";
import { openGameWindow } from "../../webview";
import { ConfirmDialog } from "../ui/ConfirmDialog";
import { GamesTable } from "../DatabasePane/GamesTable";
import {
	DeleteIcon,
	EraserIcon,
	MoveIcon,
	NewGameIcon,
	OpenGameIcon,
} from "../icons";
import { StatusBar } from "../ui/StatusBar";
import { Button } from "../ui/Button";
import { IconButton } from "../ui/IconButton";
import { LoadingState } from "../ui/LoadingState";
import { Toolbar, ToolbarSpacer } from "../ui/Toolbar";
import { StatusMessage } from "../ui/StatusMessage";
import { TabsBar } from "../ui/TabsBar";
import "./ClipboardPane.css";
import {
	type GameTransferDestination,
	type GameTransferPayload,
	readGameTransfer,
} from "../../gameTransfer";
import { GameTransferDialog } from "../GameTransferDialog";

export function ClipboardPane() {
	const [db, setDb] = createSignal<ClipboardDb | null>(null);
	const savedPane = loadClipboardPane();
	const [activePane, setActivePane] = createSignal<ClipboardPaneKind>(
		savedPane === "system" || savedPane === "scratch" ? savedPane : "system",
	);
	const [loading, setLoading] = createSignal(true);
	const [loadError, setLoadError] = createSignal<CommandError | null>(null);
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
	const [deleteTarget, setDeleteTarget] = createSignal<number[] | null>(null);
	const [deleting, setDeleting] = createSignal(false);
	const [clearTarget, setClearTarget] = createSignal(false);
	const [clearing, setClearing] = createSignal(false);
	const [moving, setMoving] = createSignal(false);
	const [gameTransfer, setGameTransfer] = createSignal<{
		transfer: GameTransferPayload;
		destination: GameTransferDestination;
		state: "calculating" | "confirm" | "importing" | "cancelling" | "result";
		progress?: ImportProgressDto | null;
		reports?: GameTransferReport[] | null;
		error?: string | null;
	} | null>(null);

	let refreshGen = 0;
	let lastSystemText = "";

	async function refresh() {
		const gen = ++refreshGen;
		try {
			const data = await clipboardList();
			if (gen !== refreshGen) return;
			setDb(data);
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

	useTauriEvent("clipboard-changed", () => void refresh());

	useTauriEvent("games-changed", () => void refresh());

	onMount(() => {
		void refresh();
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
	};

	createEffect(() => {
		saveClipboardPane(activePane());
	});

	const handleActivate = (id: number) => {
		const pane = activePane();
		const url = `/index.html?format=clipboard&pane=${pane}&game=${id}`;
		const label = `game-clipboard-${pane}-${id}`;
		openGameWindow(label, url, `Game #${id}`);
	};

	const handleOpenSelected = () => {
		const first = selection().values().next().value;
		if (first === undefined) return;
		handleActivate(first);
	};

	const handleNewGame = () => {
		const pane = activePane();
		const url = `/index.html?format=clipboard&pane=${pane}&new=1`;
		const label = `game-new-clipboard-${pane}-${Date.now()}`;
		openGameWindow(label, url, "New game");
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
		if (
			!source ||
			source.sources.some(
				(s) => s.sourceKind === "clipboard" && s.sourcePane === activePane(),
			)
		)
			return;
		e.preventDefault();
		const destination = {
			kind: "clipboard" as const,
			path: "",
			pane: activePane(),
			name: CLIPBOARD_PANE_LABELS[activePane()],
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

	const confirmGameTransfer = async () => {
		const transfer = gameTransfer();
		if (!transfer) return;
		setGameTransfer({ ...transfer, state: "importing", error: null, progress: null });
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
			await refresh();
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

	const handleMove = async () => {
		const pane = activePane();
		const ids = [...selection()];
		if (ids.length === 0 || moving()) return;
		const target = pane === "system" ? "scratch" : "system";
		setMoving(true);
		try {
			const result = await clipboardMoveGames(pane, ids);
			if (result.writeBackFailed) {
				showError(
					"Move incomplete",
					pane === "system"
						? `${result.moved} ${pluralize(result.moved, "game")} copied to the app scratch, but the system clipboard could not be rewritten. Nothing was lost.`
						: `${result.moved} ${pluralize(result.moved, "game")} could not be moved to the system clipboard, so they were left in the app scratch.`,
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
		const pane = activePane();
		const games = allGames();
		const ids = games.filter((g) => selection().has(g.id)).map((g) => g.id);
		if (ids.length === 0) return;

		if (pane === "scratch" && ids.length === games.length) {
			setClearTarget(true);
			return;
		}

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

	const handleClear = () => {
		if (activePane() !== "scratch" || allGames().length === 0) return;
		setClearTarget(true);
	};

	const handleConfirmClear = async () => {
		if (!clearTarget() || clearing()) return;
		setClearing(true);
		try {
			await clearScratchpad();
			setClearTarget(false);
			clearSelection();
			showSuccess("Cleared", "The app scratch has been cleared.");
			await refresh();
		} catch (e) {
			showError("Clear failed", extractError(e).message);
			setClearTarget(false);
			await refresh();
		} finally {
			setClearing(false);
		}
	};

	useAction({ id: "clipboard.open-game", run: handleOpenSelected });
	useAction({ id: "clipboard.new-game", run: handleNewGame });
	useAction({ id: "clipboard.move-games", run: handleMove });
	useAction({ id: "clipboard.clear-scratch", run: handleClear });
	useAction({ id: "clipboard.delete-games", run: handleDelete });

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

	const statusText = () => {
		const s = source();
		if (!s || loading()) return null;
		switch (s.status) {
			case "empty":
				return "The clipboard is empty. Copy PGN text anywhere, or create a new game.";
			case "no_games":
				return "The clipboard contains text but no PGN games were found.";
			case "parse_error":
				const count = parseErrors().length;
				return `${count} ${pluralize(count, "game")} could not be parsed and ${count !== 1 ? "are" : "is"} not shown.`;
			default:
				return null;
		}
	};

	return (
		<div class="clipboard-pane">
			<TabsBar
				value={activePane()}
				onChange={handlePaneChange}
				tabs={(["system", "scratch"] as const).map((id) => ({
					id,
					label: CLIPBOARD_PANE_LABELS[id],
				}))}
			/>
			<Toolbar class="clipboard-pane__toolbar">
				<IconButton
					disabled={selectedCount() === 0}
					onClick={() => dispatch("clipboard.open-game")}
					title="Open selected game"
					aria-label="Open selected game"
				>
					<OpenGameIcon size={toolbarIconSize(20)} />
				</IconButton>
				<IconButton
					onClick={() => dispatch("clipboard.new-game")}
					title="New game"
					aria-label="New game"
				>
					<NewGameIcon size={toolbarIconSize(20)} />
				</IconButton>
				<ToolbarSpacer />
				<Button
					variant="primary"
					disabled={selectedCount() === 0 || moving()}
					onClick={() => dispatch("clipboard.move-games")}
					title={`Move selected games to the ${activePane() === "system" ? "app scratch" : "system clipboard"}`}
					aria-label="Move selected games to the other clipboard"
				>
					<MoveIcon size={toolbarIconSize(20)} />
					<span class="clipboard-pane__move-label">
						Move to{" "}
						{activePane() === "system" ? "app scratch" : "system clipboard"}
					</span>
				</Button>
				<ToolbarSpacer />
				<Show when={activePane() === "scratch"}>
					<IconButton
						disabled={allGames().length === 0 || clearing()}
						onClick={() => dispatch("clipboard.clear-scratch")}
						title="Clear app scratch"
						aria-label="Clear app scratch"
					>
						<EraserIcon size={toolbarIconSize(20)} />
					</IconButton>
				</Show>
				<IconButton
					variant="danger"
					disabled={selectedCount() === 0 || deleting()}
					onClick={() => dispatch("clipboard.delete-games")}
					title="Delete selected games"
					aria-label="Delete selected games"
				>
					<DeleteIcon size={toolbarIconSize(20)} />
				</IconButton>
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
				<div class="clipboard-pane__table-area">
					<Show when={loading()}>
						<LoadingState label="Loading clipboard..." />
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
									<strong>{CLIPBOARD_PANE_LABELS[activePane()]}</strong>?
									This permanently removes them and cannot be undone.
								</>
							}
							confirmLabel="Delete"
							busy={deleting()}
							busyTitle="Deleting..."
							busyMessage={
								<>
									Removing <strong>{deleteTarget()!.length}</strong> game
									{deleteTarget()!.length !== 1 ? "s" : ""} from{" "}
									<strong>{CLIPBOARD_PANE_LABELS[activePane()]}</strong>...
								</>
							}
							danger
							onConfirm={handleConfirmDelete}
							onClose={() => setDeleteTarget(null)}
						/>
					</Show>
					<Show when={clearTarget()}>
						<ConfirmDialog
							title="Clear app scratch"
							message="This will permanently remove all games from the app scratch. This cannot be undone."
							confirmLabel="Clear"
							busy={clearing()}
							busyTitle="Clearing..."
							busyMessage="Emptying the app scratch..."
							danger
							onConfirm={handleConfirmClear}
							onClose={() => setClearTarget(false)}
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
		</div>
	);
}
