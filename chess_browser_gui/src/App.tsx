import { List as ToastList, Region as ToastRegion } from "@kobalte/core/toast";
import { createEffect, createSignal, onMount, Show } from "solid-js";
import { useAction, useDispatch } from "./actions";
import { extractError, getConfigDiagnostics, requestExit } from "./commands";
import { ClipboardPane } from "./components/ClipboardPane/ClipboardPane";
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
import { TasksPane } from "./components/TasksPane/TasksPane";
import { Button } from "./components/ui/Button";
import { ConfirmDialog } from "./components/ui/ConfirmDialog";
import { GlobalConfirmDialog } from "./components/ui/GlobalConfirmDialog";
import { KeybindingsDialog } from "./components/ui/KeybindingsDialog";
import { SectionSwitcher } from "./components/ui/SectionSwitcher";
import {
	DATABASES_CHANGED_EVENT,
	type DatabasesChangedPayload,
	DB_CACHE_CLEARED_EVENT,
	type DbCacheClearedPayload,
	displayNameFromPath,
} from "./fsEvents";
import { useTauriEvent } from "./lib/composables";
import { showError, showSuccess } from "./notify";
import {
	ConfigProvider,
	createConfigStore,
	useConfig,
} from "./stores/configStore";
import { dropSnapshot } from "./stores/dbPaneCache";
import { OPEN_TASKS_EVENT, TasksProvider, useTasks } from "./stores/tasksStore";
import type {
	ClipboardPaneKind,
	DbKind,
	GameFilter,
	OpenDatabase,
} from "./types";
import { applyUiPreferences } from "./uiPreferences";
import {
	hashString,
	loadSidebarWidth,
	loadSidebarWidthPercent,
	saveSidebarWidthPercent,
} from "./utils";
import { closeCurrentWindow, openGameWindow } from "./webview";
import "./App.css";
import "./toasts.css";

const DEFAULT_SIDEBAR_WIDTH = 30;
const MIN_SIDEBAR_WIDTH = 20;
const MAX_SIDEBAR_WIDTH = 80;

type AppFormat = DbKind | "clipboard";

/** Persisted main-area tab: the right pane shows either databases or tasks. */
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

function getFormat(): AppFormat {
	const format = new URLSearchParams(window.location.search).get("format");
	return format === "chessbase"
		? "chessbase"
		: format === "pgn"
			? "pgn"
			: format === "clipboard"
				? "clipboard"
				: "chess_browser";
}

interface GameViewerParams {
	dbPath: string;
	gameId: number;
	format: AppFormat;
	pane?: ClipboardPaneKind;
}

interface NewGameViewerParams {
	dbPath: string;
	format: AppFormat;
	pane?: ClipboardPaneKind;
}

interface DatabaseWindowParams {
	dbPath: string;
	dbName: string;
	kind: AppFormat;
	pane?: ClipboardPaneKind;
	initialFilter?: GameFilter;
}

function getGameViewerParams(): GameViewerParams | null {
	const params = new URLSearchParams(window.location.search);
	const gameId = params.get("game");
	if (!gameId) return null;
	const format = getFormat();
	if (format === "clipboard") {
		const pane = params.get("pane") === "app" ? "app" : "system";
		return { dbPath: "", gameId: parseInt(gameId, 10), format, pane };
	}
	const dbPath = params.get("db");
	if (dbPath) {
		return { dbPath, gameId: parseInt(gameId, 10), format };
	}
	return null;
}

function getNewGameViewerParams(): NewGameViewerParams | null {
	const params = new URLSearchParams(window.location.search);
	if (params.get("new") !== "1") return null;
	const format = getFormat();
	if (format === "clipboard") {
		const pane = params.get("pane") === "app" ? "app" : "system";
		return { dbPath: "", format, pane };
	}
	const dbPath = params.get("db");
	if (dbPath) {
		return { dbPath, format };
	}
	return null;
}

function getDatabaseWindowParams(): DatabaseWindowParams | null {
	const params = new URLSearchParams(window.location.search);
	const format = getFormat();
	if (format === "clipboard") {
		if (!params.get("game") && params.get("new") !== "1") {
			return { dbPath: "", dbName: "Clipboard", kind: "clipboard" };
		}
		return null;
	}
	const dbPath = params.get("db");
	if (dbPath && !params.get("game")) {
		const dbName = dbPath.split(/[\\/]/).pop() ?? dbPath;
		let initialFilter: GameFilter | undefined;
		const boardMode = params.get("boardMode");
		const boardFen = params.get("boardFen");
		if (boardMode === "exact" && boardFen) {
			initialFilter = { boardMode: "exact", boardFen };
		}
		return { dbPath, dbName, kind: format, initialFilter };
	}
	return null;
}

function AppContent() {
	const dispatch = useDispatch();
	const configStore = useConfig();
	const tasks = useTasks();

	const [newGameParams] = createSignal(getNewGameViewerParams());
	const [gameViewerParams] = createSignal(getGameViewerParams());
	const [dbWindowParams] = createSignal(getDatabaseWindowParams());

	let uiPreferencesApplied = false;
	let configStatusShown = false;

	createEffect(() => {
		const config = configStore.config();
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
		if (config && !uiPreferencesApplied) {
			uiPreferencesApplied = true;
			void (async () => {
				await applyUiPreferences(config);
				try {
					const diagnostics = await getConfigDiagnostics();
					for (const diagnostic of diagnostics.filter(
						(item) => item.category !== "parse",
					)) {
						showError("Configuration fallback", diagnostic.message);
					}
				} catch {
					// ignore
				}
			})();
		}
	});

	if (newGameParams()) {
		const params = newGameParams()!;
		return (
			<>
				<GameViewer
					dbPath={params.dbPath}
					format={params.format}
					pane={params.pane}
					mode="new"
				/>
				<GlobalConfirmDialog />
				<KeybindingsDialog />
				<ToastRegion class="toast-region">
					<ToastList class="toast-list" />
				</ToastRegion>
			</>
		);
	}

	if (gameViewerParams()) {
		const params = gameViewerParams()!;
		return (
			<>
				<GameViewer
					dbPath={params.dbPath}
					gameId={params.gameId}
					format={params.format}
					pane={params.pane}
				/>
				<GlobalConfirmDialog />
				<KeybindingsDialog />
				<ToastRegion class="toast-region">
					<ToastList class="toast-list" />
				</ToastRegion>
			</>
		);
	}

	if (dbWindowParams()) {
		const params = dbWindowParams()!;
		onMount(async () => {
			document.title = params.dbName;
			try {
				const { getCurrentWebviewWindow } = await import(
					"@tauri-apps/api/webviewWindow"
				);
				await getCurrentWebviewWindow().setTitle(params.dbName);
			} catch {
				// Window title updates are best-effort
			}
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
				<GlobalConfirmDialog />
				<KeybindingsDialog />
				<ToastRegion class="toast-region">
					<ToastList class="toast-list" />
				</ToastRegion>
			</>
		);
	}

	const [openDatabase, setOpenDatabase] = createSignal<OpenDatabase | null>(
		null,
	);
	const [clipboardOpen, setClipboardOpen] = createSignal(false);
	const [sidebarPercent, setSidebarPercent] = createSignal(
		DEFAULT_SIDEBAR_WIDTH,
	);
	const [isResizing, setIsResizing] = createSignal(false);
	const [mainTab, setMainTab] = createSignal<MainTab>(loadMainTab());
	const [closeGuard, setCloseGuard] = createSignal(false);

	const openTasks = () => {
		setMainTab("tasks");
		try {
			localStorage.setItem(MAIN_TAB_STORAGE_KEY, "tasks");
		} catch {
			// ignore
		}
	};

	const openDatabases = () => {
		setMainTab("databases");
		try {
			localStorage.setItem(MAIN_TAB_STORAGE_KEY, "databases");
		} catch {
			// ignore
		}
	};

	onMount(() => {
		window.addEventListener(OPEN_TASKS_EVENT, openTasks);
	});

	const handleMainTabChange = (tab: string) => {
		if (tab !== "databases" && tab !== "tasks") return;
		setMainTab(tab);
		try {
			localStorage.setItem(MAIN_TAB_STORAGE_KEY, tab);
		} catch {
			// ignore
		}
	};

	useTauriEvent("app-close-requested", () => {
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

	onMount(() => {
		const savedPercent = loadSidebarWidthPercent();
		if (savedPercent != null) {
			setSidebarPercent(
				Math.max(MIN_SIDEBAR_WIDTH, Math.min(MAX_SIDEBAR_WIDTH, savedPercent)),
			);
		} else {
			const savedPixels = loadSidebarWidth();
			if (savedPixels != null) {
				const pct = (savedPixels / window.innerWidth) * 100;
				setSidebarPercent(
					Math.max(MIN_SIDEBAR_WIDTH, Math.min(MAX_SIDEBAR_WIDTH, pct)),
				);
			}
		}
	});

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
	useTauriEvent<DatabasesChangedPayload>(DATABASES_CHANGED_EVENT, (payload) => {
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

	useTauriEvent<DbCacheClearedPayload>(DB_CACHE_CLEARED_EVENT, (payload) => {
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
			const format = db.kind === "pgn" ? "&format=pgn" : "";
			const url = `/index.html?db=${encodeURIComponent(db.path)}&new=1${format}`;
			const label = `game-new-${hashString(db.path)}-${Date.now()}`;
			openGameWindow(label, url, "New game");
			return;
		}
		// The clipboard pane owns new-game while it is open, including its
		// system/app pane selection.
		if (clipboardOpen()) return;
		const url = `/index.html?format=clipboard&pane=app&new=1`;
		const label = `game-new-clipboard-app-${Date.now()}`;
		openGameWindow(label, url, "New game");
	};
	useAction({ id: "game.new-game", run: handleNewGame });

	const handleDividerMouseDown = (e: MouseEvent) => {
		e.preventDefault();
		setIsResizing(true);
		const container = (e.target as HTMLElement).closest(
			".app-layout",
		) as HTMLElement | null;
		if (!container) return;
		const bounds = container.getBoundingClientRect();

		const onMouseMove = (e: MouseEvent) => {
			const pct = ((e.clientX - bounds.left) / bounds.width) * 100;
			setSidebarPercent(
				Math.max(MIN_SIDEBAR_WIDTH, Math.min(MAX_SIDEBAR_WIDTH, pct)),
			);
		};

		const onMouseUp = () => {
			document.removeEventListener("mousemove", onMouseMove);
			document.removeEventListener("mouseup", onMouseUp);
			setIsResizing(false);
			saveSidebarWidthPercent(sidebarPercent());
		};

		document.addEventListener("mousemove", onMouseMove);
		document.addEventListener("mouseup", onMouseUp);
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
				<div class="app-layout__main-tabs">
					<SectionSwitcher
						value={mainTab()}
						onChange={handleMainTabChange}
						ariaLabel="Main sections"
						sections={[
							{
								id: "databases",
								label: "Databases",
								icon: <DatabaseIcon size={15} />,
							},
							{
								id: "tasks",
								label:
									tasks.activeCount() > 0
										? `Tasks (${tasks.activeCount()})`
										: "Tasks",
								icon: <TasksIcon size={15} />,
							},
						]}
					/>
				</div>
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
								<p>Open a chess database to browse games</p>
								<Button
									variant="primary"
									class="app-layout__welcome-button"
									onClick={() => dispatch("game.new-game")}
									title="Open a new game in the app clipboard"
									aria-label="Open a new game in the app clipboard"
								>
									<NewGameIcon size={18} />
									<span>New game</span>
								</Button>
							</div>
						</Show>
					</div>
					<Show when={mainTab() === "tasks"}>
						<TasksPane />
					</Show>
				</div>
			</main>
			<GlobalConfirmDialog />
			<KeybindingsDialog />
			<Show when={closeGuard()}>
				<ConfirmDialog
					title="Tasks still running"
					message={
						<>
							Background operations are still running. If you quit now they will
							be stopped. Databases stay consistent either way.
						</>
					}
					confirmLabel="Quit anyway"
					onConfirm={() => void confirmExit()}
					onCancel={() => setCloseGuard(false)}
				/>
			</Show>
			<ToastRegion class="toast-region">
				<ToastList class="toast-list" />
			</ToastRegion>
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
