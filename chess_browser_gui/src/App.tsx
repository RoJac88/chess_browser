import { List as ToastList, Region as ToastRegion } from "@kobalte/core/toast";
import type { JSX } from "solid-js";
import { createEffect, createSignal, onMount, Show } from "solid-js";
import { useAction, useDispatch } from "./actions";
import { events } from "./bindings";
import { applyBoardStyles } from "./boardStyles";
import type { OpenDatabase } from "./commands";
import { ensureAppClipboard, extractError, requestExit } from "./commands";
import { ClipboardPane } from "./components/ClipboardPane/ClipboardPane";
import { CrosstableWindow } from "./components/Crosstable/CrosstableWindow";
import { DatabaseHeader } from "./components/DatabasePane/DatabaseHeader";
import { DatabasePane } from "./components/DatabasePane/DatabasePane";
import { FileExplorer } from "./components/FileExplorer";
import { GameViewer } from "./components/GameViewer/GameViewer";
import {
	ChessIcon,
	DatabaseIcon,
	NewGameIcon,
	TasksIcon,
} from "./components/icons";
import { KeybindingsDialog } from "./components/KeybindingEditor/KeybindingsDialog";
import { TasksPane } from "./components/TasksPane/TasksPane";
import { UpdateDialog } from "./components/UpdateDialog";
import { Button } from "./components/ui/Button";
import { ConfirmDialog } from "./components/ui/ConfirmDialog";
import { TabsBar } from "./components/ui/TabsBar";
import { useTauriEvent } from "./lib/composables";
import {
	getCrosstableParams,
	getDatabaseWindowParams,
	getGameViewerParams,
	getNewGameViewerParams,
} from "./lib/location";
import { displayNameFromPath } from "./lib/path";
import { createPaneResize } from "./lib/usePaneResize";
import { showError, showSuccess } from "./notify";
import {
	ConfigProvider,
	createConfigStore,
	useConfig,
} from "./stores/configStore";
import { dropSnapshot } from "./stores/dbPaneCache";
import { OPEN_TASKS_EVENT, TasksProvider, useTasks } from "./stores/tasksStore";
import { checkForUpdateAtStartup } from "./stores/updates";
import { applyPresentation } from "./uiPreferences";
import { loadSidebarWidth } from "./utils";
import {
	closeCurrentWindow,
	openNewGameWindow,
	setCurrentWindowTitle,
} from "./webview";
import "./App.css";
import "./toasts.css";

const DEFAULT_SIDEBAR_WIDTH = 30;
const MIN_SIDEBAR_WIDTH = 20;
const MAX_SIDEBAR_WIDTH = 80;

type MainTab = "databases" | "tasks";

const MAIN_TAB_STORAGE_KEY = "main.tab";

function loadMainTab(): MainTab {
	try {
		return localStorage.getItem(MAIN_TAB_STORAGE_KEY) === "tasks"
			? "tasks"
			: "databases";
	} catch {
		return "databases";
	}
}

function persistMainTab(tab: MainTab): void {
	try {
		localStorage.setItem(MAIN_TAB_STORAGE_KEY, tab);
	} catch {
		// ignore
	}
}

function AppToasts() {
	return (
		<ToastRegion class="toast-region">
			<ToastList class="toast-list" />
		</ToastRegion>
	);
}

/** Per-window singleton dialogs + toasts, shared by every window kind. */
function WindowChrome(props: { children?: JSX.Element }) {
	return (
		<>
			<KeybindingsDialog />
			<UpdateDialog />
			{props.children}
			<AppToasts />
		</>
	);
}

function AppContent() {
	const dispatch = useDispatch();
	const configStore = useConfig();
	const tasks = useTasks();

	const newGameParams = getNewGameViewerParams();
	const gameViewerParams = getGameViewerParams();
	const crosstableParams = getCrosstableParams();
	const dbWindowParams = getDatabaseWindowParams();

	let configStatusShown = false;
	let diagnosticsShown = false;

	createEffect(() => {
		const loadStatus = configStore.loadStatus();
		if (loadStatus && !configStatusShown) {
			configStatusShown = true;
			if (loadStatus.kind === "created") {
				showSuccess(
					"Configuration created",
					`New config file generated at ${loadStatus.path}`,
				);
			} else if (loadStatus.kind === "invalid" || loadStatus.kind === "error") {
				showError(
					"Configuration error",
					loadStatus.message ?? `Could not load ${loadStatus.path}`,
				);
			}
		}
		// Startup-only: diagnostics arrive with the load status from the
		// single config read.
		const diagnostics = configStore.diagnostics();
		if (diagnostics.length > 0 && !diagnosticsShown) {
			diagnosticsShown = true;
			for (const diagnostic of diagnostics.filter(
				(item) => item.category !== "parse",
			)) {
				showError("Configuration fallback", diagnostic.message);
			}
		}
	});

	// Presentation (theme, font, icon size) re-applies on every config
	// change in every window so settings saved anywhere propagate live.
	createEffect(() => {
		const config = configStore.config();
		if (config) applyPresentation(config);
	});

	// Board and piece assets resolve asynchronously (image probing); only
	// re-apply when the relevant slice actually changes.
	let appliedBoardKey: string | null = null;
	createEffect(() => {
		const config = configStore.config();
		if (!config) return;
		const key = JSON.stringify([
			config.pieceSet,
			config.boardStyle,
			config.pieceSets,
			config.boards,
		]);
		if (key === appliedBoardKey) return;
		appliedBoardKey = key;
		void applyBoardStyles(config);
	});

	// Create the app clipboard PGN file at startup if missing, so the
	// DatabasePane-backed clipboard has a database to open.
	onMount(() => {
		void ensureAppClipboard().catch((e) => {
			showError("Could not open the app clipboard", extractError(e).message);
		});
	});

	if (newGameParams) {
		const params = newGameParams;
		return (
			<>
				<GameViewer
					dbPath={params.dbPath}
					format={params.format}
					pane={params.pane}
					mode="new"
				/>
				<WindowChrome />
			</>
		);
	}

	if (gameViewerParams) {
		const params = gameViewerParams;
		return (
			<>
				<GameViewer
					dbPath={params.dbPath}
					gameId={params.gameId}
					format={params.format}
					pane={params.pane}
					playlistKey={params.playlistKey}
				/>
				<WindowChrome />
			</>
		);
	}

	if (crosstableParams) {
		return (
			<>
				<CrosstableWindow {...crosstableParams} />
				<WindowChrome />
			</>
		);
	}

	if (dbWindowParams) {
		const params = dbWindowParams;
		onMount(() => {
			void setCurrentWindowTitle(params.dbName);
		});
		return (
			<>
				{params.kind === "clipboard" ? (
					<ClipboardPane />
				) : (
					<DatabasePane
						database={{
							path: params.dbPath,
							name: params.dbName,
							kind: params.kind,
						}}
						initialFilter={params.initialFilter}
						onClose={closeCurrentWindow}
					/>
				)}
				<WindowChrome />
			</>
		);
	}

	const [openDatabase, setOpenDatabase] = createSignal<OpenDatabase | null>(
		null,
	);
	const [clipboardOpen, setClipboardOpen] = createSignal(false);
	const sidebar = createPaneResize({
		storageKey: "chessBrowser.sidebarWidthPercent",
		min: MIN_SIDEBAR_WIDTH,
		max: MAX_SIDEBAR_WIDTH,
		defaultPercent: DEFAULT_SIDEBAR_WIDTH,
		anchor: "left",
		legacyLoadPx: loadSidebarWidth,
	});
	const sidebarPercent = sidebar.percent;
	const isResizing = sidebar.resizing;
	const [mainTab, setMainTab] = createSignal<MainTab>(loadMainTab());
	const [closeGuard, setCloseGuard] = createSignal(false);

	const openTasks = () => {
		setMainTab("tasks");
		persistMainTab("tasks");
	};

	const openDatabases = () => {
		setMainTab("databases");
		persistMainTab("databases");
	};

	onMount(() => {
		window.addEventListener(OPEN_TASKS_EVENT, openTasks);
		sidebar.installWindowHandlers(() =>
			document.querySelector<HTMLElement>(".app-layout"),
		);
	});

	const handleMainTabChange = (tab: string) => {
		if (tab !== "databases" && tab !== "tasks") return;
		setMainTab(tab as MainTab);
		persistMainTab(tab as MainTab);
	};

	// Once per start and only here: this code runs in the main window alone.
	let updateCheckDone = false;
	createEffect(() => {
		const config = configStore.config();
		if (!config || updateCheckDone) return;
		updateCheckDone = true;
		if (config.checkForUpdates !== false) void checkForUpdateAtStartup();
	});

	useTauriEvent(events.appCloseRequested, () => {
		setCloseGuard(true);
	});

	const confirmExit = async () => {
		setCloseGuard(false);
		try {
			await requestExit();
		} catch (e) {
			showError("Could not close the app", extractError(e).message);
		}
	};

	const handleDatabaseOpen = (db: OpenDatabase) => {
		setClipboardOpen(false);
		setOpenDatabase((prev) => (prev && prev.path === db.path ? prev : db));
		// Activate the database that was just clicked in the left pane.
		openDatabases();
	};

	const handleClipboardOpen = () => {
		setOpenDatabase(null);
		setClipboardOpen(true);
	};

	const handleCloseDatabase = () => {
		setOpenDatabase(null);
	};

	// React to databases being deleted, renamed, or moved from the file
	// explorer (possibly in another window): close the right pane for deleted
	// databases and follow renames so browsing keeps working.
	useTauriEvent(events.databasesChanged, (payload) => {
		// Forget cached pane data for paths that vanished or moved before
		// any window-specific handling, so a later open cannot hydrate from
		// a snapshot of a database that no longer exists at that path.
		for (const deleted of payload.deletedPaths) dropSnapshot(deleted);
		for (const rename of payload.renamedPaths) dropSnapshot(rename.from);
		const active = openDatabase();
		if (!active) return;
		if (payload.deletedPaths.includes(active.path)) {
			setOpenDatabase(null);
			return;
		}
		const rename = payload.renamedPaths.find(
			(entry) => entry.from === active.path,
		);
		if (rename) {
			setOpenDatabase({
				...active,
				path: rename.to,
				name: displayNameFromPath(rename.to),
			});
		}
	});

	useTauriEvent(events.dbCacheCleared, (payload) => {
		dropSnapshot(payload.path);
	});

	const handleNewGame = () => {
		const db = openDatabase();
		if (db) {
			if (db.kind === "chessbase") {
				showError(
					"Read-only database",
					"ChessBase databases are read-only — create a new game in the clipboard or a writable database.",
				);
				return;
			}
			openNewGameWindow({
				kind: "database",
				path: db.path,
				format: db.kind,
			});
			return;
		}
		// The clipboard pane owns new-game while it is open, including its
		// system/app pane selection.
		if (clipboardOpen()) return;
		openNewGameWindow({ kind: "clipboard", pane: "app" });
	};
	useAction({ id: "game.new-game", run: handleNewGame });

	const handleDividerMouseDown = (e: MouseEvent) => {
		const container = (e.target as HTMLElement).closest(
			".app-layout",
		) as HTMLElement | null;
		sidebar.startResize(e, container);
	};

	return (
		<div
			class="app-layout"
			classList={{ "app-layout--resizing": isResizing() }}
		>
			<div
				class="app-layout__sidebar"
				style={{ width: `${sidebarPercent()}%` }}
			>
				<FileExplorer
					onDatabaseOpen={handleDatabaseOpen}
					activeDbPath={openDatabase()?.path ?? null}
					onClipboardOpen={handleClipboardOpen}
					activeClipboard={clipboardOpen()}
				/>
			</div>
			<div class="app-layout__divider" onMouseDown={handleDividerMouseDown} />
			<main class="app-layout__main">
				<TabsBar
					class="app-layout__main-tabs"
					value={mainTab()}
					onChange={handleMainTabChange}
					ariaLabel="Main sections"
					tabs={[
						{
							id: "databases",
							label: "Databases",
							icon: <DatabaseIcon size={14} />,
						},
						{
							id: "tasks",
							label: "Tasks",
							icon: <TasksIcon size={14} />,
							badge: tasks.activeCount() || null,
						},
					]}
				/>
				<div class="app-layout__main-content">
					<div
						class="app-layout__databases"
						classList={{
							"app-layout__pane--hidden": mainTab() !== "databases",
						}}
					>
						<Show when={openDatabase()} keyed>
							{(db) => (
								<>
									<DatabaseHeader name={db.name} />
									<DatabasePane
										database={db}
										onClose={handleCloseDatabase}
										onConvertSuccess={(newDb) => handleDatabaseOpen(newDb)}
									/>
								</>
							)}
						</Show>
						<Show when={!openDatabase() && clipboardOpen()}>
							<DatabaseHeader name="Clipboard" />
							<ClipboardPane />
						</Show>
						<Show when={!openDatabase() && !clipboardOpen()}>
							<div class="app-layout__welcome">
								<span class="app-layout__welcome-icon">
									<ChessIcon size={48} />
								</span>
								<h2 class="app-layout__welcome-title">No database open</h2>
								<p class="app-layout__welcome-text">
									Select a database in the explorer to browse its games, or
									start something new.
								</p>
								<div class="app-layout__welcome-actions">
									<Button
										variant="primary"
										onClick={() => dispatch("explorer.new-database")}
									>
										<DatabaseIcon size={16} />
										<span>New database…</span>
									</Button>
									<Button
										onClick={() => dispatch("game.new-game")}
										title="Open a new game in the app clipboard"
									>
										<NewGameIcon size={16} />
										<span>New game</span>
									</Button>
								</div>
							</div>
						</Show>
					</div>
					<Show when={mainTab() === "tasks"}>
						<TasksPane />
					</Show>
				</div>
			</main>
			<WindowChrome>
				<Show when={closeGuard()}>
					<ConfirmDialog
						title="Tasks still running"
						message={
							<>
								Background operations are still running. If you quit now they
								will be stopped. Databases stay consistent either way.
							</>
						}
						confirmLabel="Quit anyway"
						onConfirm={() => void confirmExit()}
						onCancel={() => setCloseGuard(false)}
					/>
				</Show>
			</WindowChrome>
		</div>
	);
}

export function App() {
	const configStore = createConfigStore();
	return (
		<ConfigProvider store={configStore}>
			<TasksProvider>
				<AppContent />
			</TasksProvider>
		</ConfigProvider>
	);
}
