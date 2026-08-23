import { Separator } from "@kobalte/core/separator";
import { createEffect, createSignal, For, onMount, Show } from "solid-js";
import { useAction, useDispatch } from "../actions";
import type { ImportProgressDto, IngestReport } from "../commands";
import {
	cancelImport,
	createDatabase,
	createFolder,
	createPgnDatabase,
	deleteEntries,
	extractError,
	type GameTransferReport,
	getDefaultDirectory,
	importGameTransfer,
	importPgnsWithProgress,
	inspectGameTransfer,
	listDirectory,
	moveEntries,
	purgeDeletedGames,
	renameEntry,
	resolveFavorites,
	trashEntries,
} from "../commands";
import { emitDatabasesChanged } from "../fsEvents";
import { readFileMovePaths, setFileMove } from "../gameTransfer";
import { useTauriEvent } from "../lib/composables";
import { showError, showSuccess } from "../notify";
import { useConfig } from "../stores/configStore";
import type {
	ExplorerSortBy,
	ExplorerSortConfig,
	FavoriteEntry,
	FsEntry,
	OpenDatabase,
} from "../types";
import { toolbarIconSize } from "../uiPreferences";
import {
	hashString,
	loadLastOpenedDir,
	normalizeExplorerPath,
	parentPath,
	pluralize,
	saveLastOpenedDir,
} from "../utils";
import { AddressBar } from "./AddressBar";
import { EntryList } from "./EntryList";
import { FavoritesList } from "./FavoritesList";
import { ImportDialog } from "./ImportDialog";
import {
	ArrowDownIcon,
	ArrowUpIcon,
	ClipboardIcon,
	DatabaseIcon,
	DeleteIcon,
	DirectoryIcon,
	EditIcon,
	EraserIcon,
	ExternalLinkIcon,
	GearIcon,
	InfoIcon,
	PgnFileIcon,
	RefreshIcon,
	SortIcon,
	StarIcon,
} from "./icons";
import { NameInputDialog } from "./NameInputDialog";
import { PropertiesDialog } from "./PropertiesDialog";
import { PurgeDialog } from "./PurgeDialog";
import { SettingsModal } from "./SettingsModal";
import { ConfirmDialog } from "./ui/ConfirmDialog";
import { ContextMenu } from "./ui/ContextMenu";
import { IconButton } from "./ui/IconButton";
import { StatusMessage } from "./ui/StatusMessage";
import { Toolbar } from "./ui/Toolbar";
import "./FileExplorer.css";
import {
	type GameTransferDestination,
	type GameTransferPayload,
	readGameTransfer,
	setGameTransfer as setTransferPayload,
} from "../gameTransfer";
import { acceptImportProgress } from "../lib/importProgress";
import { GameTransferDialog } from "./GameTransferDialog";

const FALLBACK_PATH = "/";
const MAX_PATH_HISTORY = 50;

const DEFAULT_EXPLORER_SORT: ExplorerSortConfig = {
	sortBy: "type",
	direction: "asc",
};

function validExplorerSort(value: unknown): value is ExplorerSortConfig {
	if (value == null || typeof value !== "object") return false;
	const sort = value as Record<string, unknown>;
	return (
		(sort.sortBy === "name" ||
			sort.sortBy === "type" ||
			sort.sortBy === "size") &&
		(sort.direction === "asc" || sort.direction === "desc")
	);
}

function sortEntries(
	entries: FsEntry[],
	config: ExplorerSortConfig,
): FsEntry[] {
	const typeOrder: Record<FsEntry["entry_type"], number> = {
		database: 0,
		directory: 1,
		pgn_file: 2,
	};
	const direction = config.direction === "asc" ? 1 : -1;

	return [...entries].sort((a, b) => {
		let result = 0;
		if (config.sortBy === "name") {
			result = a.name
				.toLocaleLowerCase()
				.localeCompare(b.name.toLocaleLowerCase());
		} else if (config.sortBy === "type") {
			result = typeOrder[a.entry_type] - typeOrder[b.entry_type];
		} else {
			result = (a.size_bytes ?? 0) - (b.size_bytes ?? 0);
		}
		if (result !== 0) return result * direction;
		return a.name.toLocaleLowerCase().localeCompare(b.name.toLocaleLowerCase());
	});
}

function formatDeleteLabels(labels: string[]): string {
	if (labels.length === 1) return labels[0];
	if (labels.length <= 3) return labels.join(", ");
	const rest = labels.length - 3;
	return `${labels.slice(0, 3).join(", ")} and ${rest} more`;
}

interface FileExplorerProps {
	onDatabaseOpen?: (db: OpenDatabase) => void;
	activeDbPath?: string | null;
	onClipboardOpen?: () => void;
	activeClipboard?: boolean;
}

export function FileExplorer(props: FileExplorerProps) {
	const dispatch = useDispatch();
	const configStore = useConfig();
	const [currentPath, setCurrentPath] = createSignal(FALLBACK_PATH);
	const [pathHistory, setPathHistory] = createSignal<string[]>([]);
	const [entries, setEntries] = createSignal<FsEntry[]>([]);
	const [sortConfig, setSortConfig] = createSignal<ExplorerSortConfig>(
		DEFAULT_EXPLORER_SORT,
	);
	const [selectedIndex, setSelectedIndex] = createSignal<number | null>(null);
	const [error, setError] = createSignal<string | null>(null);
	const [favorites, setFavorites] = createSignal<FavoriteEntry[]>([]);
	const [favoritePaths, setFavoritePaths] = createSignal<string[]>([]);
	const [contextMenu, setContextMenu] = createSignal<{
		x: number;
		y: number;
		entry: FsEntry;
	} | null>(null);
	const [clipboardContextMenu, setClipboardContextMenu] = createSignal<{
		x: number;
		y: number;
	} | null>(null);
	const [emptyContextMenu, setEmptyContextMenu] = createSignal<{
		x: number;
		y: number;
	} | null>(null);
	const [propertiesEntry, setPropertiesEntry] = createSignal<FsEntry | null>(
		null,
	);
	const [newDbOpen, setNewDbOpen] = createSignal(false);
	const [newPgnOpen, setNewPgnOpen] = createSignal(false);
	const [newFolderOpen, setNewFolderOpen] = createSignal(false);
	const [settingsOpen, setSettingsOpen] = createSignal(false);
	const [selectedFavoritePath, setSelectedFavoritePath] = createSignal<
		string | null
	>(null);
	const [selectedIndices, setSelectedIndices] = createSignal<Set<number>>(
		new Set(),
	);
	const [lastExtendedIndex, setLastExtendedIndex] = createSignal<number | null>(
		null,
	);
	const [lastClickedIndex, setLastClickedIndex] = createSignal<number | null>(
		null,
	);
	const [dragOverPath, setDragOverPath] = createSignal<string | null>(null);
	const [draggingPath, setDraggingPath] = createSignal<string | null>(null);
	let favoritesInitialized = false;
	const [importDialog, setImportDialog] = createSignal<{
		dbPath: string;
		dbName: string;
		pgnFiles: { path: string; name: string }[];
	} | null>(null);
	const [importDialogState, setImportDialogState] = createSignal<
		"confirm" | "importing" | "cancelling" | "result"
	>("confirm");
	const [importResult, setImportResult] = createSignal<IngestReport[] | null>(
		null,
	);
	const [importError, setImportError] = createSignal<string | null>(null);
	const [importProgress, setImportProgress] =
		createSignal<ImportProgressDto | null>(null);
	const [gameTransfer, setGameTransfer] = createSignal<{
		transfer: GameTransferPayload;
		destination: GameTransferDestination;
		state: "calculating" | "confirm" | "importing" | "cancelling" | "result";
		progress?: ImportProgressDto | null;
		reports?: GameTransferReport[] | null;
		error?: string | null;
	} | null>(null);
	const [purgeTarget, setPurgeTarget] = createSignal<{
		entry: FsEntry;
		state: "confirm" | "purging";
		error: string | null;
	} | null>(null);
	const [renameTarget, setRenameTarget] = createSignal<FsEntry | null>(null);
	const [deleteConfirm, setDeleteConfirm] = createSignal<{
		paths: string[];
		labels: string[];
	} | null>(null);
	const [deleting, setDeleting] = createSignal(false);

	const loadDirectory = async (path: string) => {
		path = normalizeExplorerPath(path);
		setSelectedIndex(null);
		setLastExtendedIndex(null);
		setSelectedFavoritePath(null);
		setError(null);
		try {
			const result = await listDirectory(path);
			setEntries(sortEntries(result, sortConfig()));
		} catch {
			setEntries([]);
			setError(`Could not list directory: ${path}`);
			return false;
		}
		return true;
	};

	createEffect(() => {
		const config = configStore.config();
		if (!config || favoritesInitialized) return;
		favoritesInitialized = true;
		if (validExplorerSort(config.explorerSort)) {
			setSortConfig(config.explorerSort);
		}
		const paths = (config.favorites || []).map(normalizeExplorerPath);
		setFavoritePaths(paths);
		if (paths.length > 0) {
			void resolveFavorites(paths)
				.then(setFavorites)
				.catch(() => {});
		}
	});

	onMount(async () => {
		try {
			const lastDir = loadLastOpenedDir();
			if (lastDir) {
				const normalized = normalizeExplorerPath(lastDir);
				if (await loadDirectory(normalized)) {
					setCurrentPath(normalized);
					return;
				}
			}
		} catch {
			// fall through to default
		}

		try {
			const configured = configStore.config()?.defaultDirectory;
			if (configured) {
				const normalized = normalizeExplorerPath(configured);
				if (await loadDirectory(normalized)) {
					setCurrentPath(normalized);
					return;
				}
			}
		} catch {
			// fall through to the home directory
		}

		try {
			const home = await getDefaultDirectory();
			const normalized = normalizeExplorerPath(home);
			if (await loadDirectory(normalized)) setCurrentPath(normalized);
		} catch {
			await loadDirectory(FALLBACK_PATH);
		}
	});

	const saveFavorites = async (paths: string[]) => {
		void configStore.save({ favorites: paths }).catch(() => {});
	};

	const loadFavorites = async () => {
		const paths = favoritePaths();
		if (paths.length > 0) {
			try {
				const resolved = await resolveFavorites(paths);
				setFavorites(resolved);
			} catch {
				setFavorites([]);
			}
		} else {
			setFavorites([]);
		}
	};

	const clearFavoriteStatus = (path: string) => {
		setFavorites((current) =>
			current.map((entry) =>
				entry.path === path
					? { ...entry, status: "available", error: null }
					: entry,
			),
		);
	};

	const handleDatabaseOpenFailed = (payload: {
		path?: string;
		code?: string;
		message?: string;
	}) => {
		if (!payload.path) return;
		const path = payload.path;
		const code = payload.code ?? "error";
		const message = payload.message ?? "The database could not be opened.";
		const status: FavoriteEntry["status"] =
			code === "database_not_found"
				? "missing"
				: code === "database_access_denied"
					? "access_denied"
					: "invalid";

		if (code === "database_not_found") {
			setEntries((current) => current.filter((entry) => entry.path !== path));
			if (selectedFavoritePath() === path && !favoritePaths().includes(path)) {
				setSelectedFavoritePath(null);
				setSelectedIndex(null);
			} else if (selectedFavoritePath() === path) {
				setSelectedIndex(null);
			}
		}
		setFavorites((current) =>
			current.map((entry) =>
				entry.path === path ? { ...entry, status, error: message } : entry,
			),
		);
	};

	useTauriEvent<{ path?: string; code?: string; message?: string }>(
		"database-open-failed",
		handleDatabaseOpenFailed,
	);

	const navigateTo = async (path: string, recordHistory = true) => {
		path = normalizeExplorerPath(path);
		const previousPath = currentPath();
		if (!(await loadDirectory(path))) return false;
		if (recordHistory && path !== previousPath) {
			setPathHistory((history) =>
				[...history, previousPath].slice(-MAX_PATH_HISTORY),
			);
		}
		setCurrentPath(path);
		saveLastOpenedDir(path);
		void configStore.save({ favorites: favoritePaths() }).catch(() => {});
		return true;
	};

	const handleNavigate = async (path: string) => {
		await navigateTo(path);
	};

	const handleUp = async () => {
		const parent = parentPath(currentPath());
		if (parent !== currentPath()) {
			await navigateTo(parent);
		}
	};

	const handleBack = async () => {
		const history = pathHistory();
		const previousPath = history[history.length - 1];
		if (!previousPath) return;
		if (await navigateTo(previousPath, false)) {
			setPathHistory(history.slice(0, -1));
		}
	};

	const handleSelect = (index: number) => {
		setSelectedIndex(index);
		setLastClickedIndex(index);
		setLastExtendedIndex(null);
	};

	const handleActivate = async (entry: FsEntry) => {
		if (entry.entry_type === "database") {
			clearFavoriteStatus(entry.path);
			setSelectedFavoritePath(entry.path);
			const idx = entries().findIndex((e) => e.path === entry.path);
			if (idx >= 0) setSelectedIndex(idx);
			props.onDatabaseOpen?.({
				path: entry.path,
				name: entry.name,
				kind: "chess_browser",
			});
		} else if (entry.entry_type === "pgn_file") {
			setSelectedFavoritePath(entry.path);
			const idx = entries().findIndex((e) => e.path === entry.path);
			if (idx >= 0) setSelectedIndex(idx);
			props.onDatabaseOpen?.({
				path: entry.path,
				name: entry.name,
				kind: "pgn",
			});
		} else if (entry.entry_type === "directory") {
			await navigateTo(entry.path);
		}
	};

	const handleOpenClipboard = () => {
		const label = "clipboard-db";
		const url = "/index.html?format=clipboard";
		import("@tauri-apps/api/webviewWindow")
			.then(async ({ WebviewWindow }) => {
				const existing = await WebviewWindow.getByLabel(label);
				if (existing) {
					await existing.setFocus();
					return;
				}
				const win = new WebviewWindow(label, {
					url,
					title: "Clipboard",
					width: 900,
					height: 600,
					center: true,
				});
				win.once("tauri://error", (e) => {
					console.error("Failed to open clipboard window:", e);
					showError(
						"Failed to open window",
						"The clipboard window could not be opened.",
					);
				});
			})
			.catch((e) => {
				console.error("Failed to open clipboard window:", e);
				showError("Failed to open window", String(e));
			});
	};

	const handleOpenInWindow = (entry: FsEntry) => {
		if (entry.entry_type !== "database" && entry.entry_type !== "pgn_file")
			return;
		clearFavoriteStatus(entry.path);
		setSelectedFavoritePath(entry.path);
		const idx = entries().findIndex((e) => e.path === entry.path);
		if (idx >= 0) setSelectedIndex(idx);

		const label = `db-${hashString(entry.path)}`;
		const format = entry.entry_type === "pgn_file" ? "&format=pgn" : "";
		const url = `/index.html?db=${encodeURIComponent(entry.path)}${format}`;
		import("@tauri-apps/api/webviewWindow")
			.then(async ({ WebviewWindow }) => {
				const existing = await WebviewWindow.getByLabel(label);
				if (existing) {
					await existing.setFocus();
					return;
				}
				const win = new WebviewWindow(label, {
					url,
					title: entry.name,
					width: 900,
					height: 600,
					center: true,
				});
				win.once("tauri://error", (e) => {
					console.error("Failed to open database window:", e);
					showError(
						"Failed to open window",
						"The database window could not be opened.",
					);
				});
			})
			.catch((e) => {
				console.error("Failed to open database window:", e);
				showError("Failed to open window", String(e));
			});
	};

	const handleClearSelection = () => {
		setSelectedIndex(null);
		setSelectedIndices(new Set<number>());
		setLastClickedIndex(null);
		setLastExtendedIndex(null);
	};

	const handleMultiSelect = (index: number) => {
		setSelectedIndices((prev) => {
			const next = new Set(prev);
			if (next.has(index)) next.delete(index);
			else next.add(index);
			return next;
		});
		setLastClickedIndex(index);
		setLastExtendedIndex(null);
	};

	const handleRangeSelect = (index: number) => {
		const from = lastClickedIndex() ?? index;
		const to = index;
		const start = Math.min(from, to);
		const end = Math.max(from, to);
		const allSelectableIndices: number[] = [];
		for (let i = start; i <= end; i++) {
			const entry = entries()[i];
			if (
				entry &&
				(entry.entry_type === "database" || entry.entry_type === "pgn_file")
			) {
				allSelectableIndices.push(i);
			}
		}
		setSelectedIndices(new Set(allSelectableIndices));
		setLastExtendedIndex(null);
	};

	const isGameEntry = (entry: FsEntry) =>
		entry.entry_type === "database" || entry.entry_type === "pgn_file";

	const dragSelection = (entry: FsEntry): FsEntry[] => {
		const multi = selectedIndices();
		if (multi.size > 0) {
			const selectedEntries = [...multi]
				.map((index) => entries()[index])
				.filter((item): item is FsEntry => item != null && isGameEntry(item));
			return selectedEntries.some((item) => item.path === entry.path)
				? selectedEntries
				: [entry];
		}
		return [entry];
	};

	const handleSourceDragStart = (entry: FsEntry, e: DragEvent) => {
		const dragged = dragSelection(entry);
		if (dragged.length === 0) return;
		setDraggingPath(entry.path);
		setFileMove(
			e,
			dragged.map((item) => item.path),
		);
		const gameEntries = dragged.filter(isGameEntry);
		if (gameEntries.length === 0) return;
		setTransferPayload(e, {
			version: 1,
			sources: gameEntries.map((item) => ({
				sourceKind: item.entry_type === "pgn_file" ? "pgn" : "chess_browser",
				sourcePath: item.path,
				sourcePane: null,
				sourceIds: [],
				allGames: true,
				sourceName: item.name,
				count: 0,
			})),
		});
	};

	const handleDragEnd = (entry: FsEntry, _e: DragEvent) => {
		if (draggingPath() === entry.path) setDraggingPath(null);
	};

	const handleDragEnter = (entry: FsEntry, _e: DragEvent) => {
		if (entry.entry_type === "database" || entry.entry_type === "directory") {
			setDragOverPath(entry.path);
		}
	};

	const handleDragLeave = (_entry: FsEntry, _e: DragEvent) => {
		setDragOverPath(null);
	};

	const handleDrop = async (entry: FsEntry, e: DragEvent) => {
		setDragOverPath(null);
		if (entry.entry_type === "directory") {
			const movePaths = readFileMovePaths(e);
			if (!movePaths) return;
			e.preventDefault();
			await performMove(movePaths, entry.path);
			return;
		}
		const gameSource = readGameTransfer(e);
		if (gameSource && entry.entry_type === "database") {
			e.preventDefault();
			const destination = {
				kind: "chess_browser" as const,
				path: entry.path,
				pane: null,
				name: entry.name,
			};
			setGameTransfer({
				transfer: gameSource,
				destination,
				state: "calculating",
				reports: null,
				error: null,
			});
			try {
				const inspected = await inspectGameTransfer(
					gameSource.sources.map((source) => ({
						sourceKind: source.sourceKind,
						sourcePath: source.sourcePath,
						sourcePane: source.sourcePane,
						sourceIds: source.sourceIds,
						allGames: source.allGames,
						sourceName: source.sourceName,
					})),
				);
				const current = gameTransfer();
				if (!current || current.state !== "calculating") {
					setGameTransfer(null);
					return;
				}
				const transfer = {
					...gameSource,
					sources: gameSource.sources.map((source, index) => ({
						...source,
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
				setGameTransfer({
					transfer: gameSource,
					destination,
					state: "result",
					reports: null,
					error: extractError(error).message,
				});
				showError("Import unavailable", extractError(error).message);
			}
			return;
		}
		const raw = e.dataTransfer?.getData("application/json");
		if (!raw) return;
		let pgnPaths: string[];
		try {
			pgnPaths = JSON.parse(raw);
		} catch {
			return;
		}
		if (!Array.isArray(pgnPaths) || pgnPaths.length === 0) return;

		if (entry.entry_type === "database") {
			setImportDialog({
				dbPath: entry.path,
				dbName: entry.name,
				pgnFiles: pgnPaths.map((p) => ({
					path: p,
					name: p.split("/").pop() || p,
				})),
			});
			setImportDialogState("confirm");
			setImportResult(null);
			setImportError(null);
		} else if (entry.entry_type === "pgn_file") {
			showError(
				"Not supported",
				"Importing a database into a PGN file is not supported.",
			);
		}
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

	const handleImportConfirm = async () => {
		const dlg = importDialog();
		if (!dlg) return;
		setImportDialogState("importing");
		setImportProgress(null);
		try {
			const result = await importPgnsWithProgress(
				dlg.dbPath,
				dlg.pgnFiles.map((f) => f.path),
				(p) => setImportProgress((current) => acceptImportProgress(current, p)),
			);
			setImportResult(result);
			setImportDialogState("result");
		} catch (e) {
			if (importDialogState() === "cancelling") {
				setImportDialog(null);
				showSuccess(
					"Import cancelled",
					"The import was stopped. The database is in a consistent state.",
				);
				return;
			}
			setImportError(extractError(e).message);
			setImportDialogState("result");
		}
	};

	const handleImportAbort = async () => {
		setImportDialogState("cancelling");
		cancelImport();
	};

	const handleImportClose = () => {
		setImportDialog(null);
	};

	const handlePurge = async () => {
		const target = purgeTarget();
		if (!target) return;
		setPurgeTarget({ ...target, state: "purging", error: null });
		try {
			const count = await purgeDeletedGames(target.entry.path);
			setPurgeTarget(null);
			if (count === 0) {
				showSuccess(
					"Nothing to remove",
					`${target.entry.name} has no deleted games.`,
				);
			} else {
				showSuccess(
					"Purge complete",
					`Removed ${count} deleted ${pluralize(count, "game")} from ${target.entry.name}.`,
				);
			}
		} catch (e) {
			const message = extractError(e).message;
			setPurgeTarget({ ...target, state: "confirm", error: message });
			showError("Purge failed", message);
		}
	};

	const handleCreateDatabase = async (name: string) => {
		await createDatabase(currentPath(), name);
		setNewDbOpen(false);
		await loadDirectory(currentPath());
		const idx = entries().findIndex(
			(e) => e.name === name && e.entry_type === "database",
		);
		if (idx >= 0) setSelectedIndex(idx);
	};

	const handleCreatePgnDatabase = async (name: string) => {
		const entry = await createPgnDatabase(currentPath(), name);
		setNewPgnOpen(false);
		await loadDirectory(currentPath());
		const idx = entries().findIndex((e) => e.path === entry.path);
		if (idx >= 0) setSelectedIndex(idx);
	};

	const handleCreateFolder = async (name: string) => {
		await createFolder(currentPath(), name);
		setNewFolderOpen(false);
		await loadDirectory(currentPath());
		const idx = entries().findIndex(
			(e) => e.name === name && e.entry_type === "directory",
		);
		if (idx >= 0) setSelectedIndex(idx);
	};

	const currentSelection = (): FsEntry[] => {
		const multi = selectedIndices();
		if (multi.size > 0) {
			return [...multi]
				.map((index) => entries()[index])
				.filter((item): item is FsEntry => item != null && isGameEntry(item));
		}
		const single = selectedIndex();
		if (single == null) return [];
		const entry = entries()[single];
		return entry ? [entry] : [];
	};

	const pruneFavorites = async (removedPaths: string[]) => {
		const remaining = favoritePaths().filter(
			(path) => !removedPaths.includes(path),
		);
		if (remaining.length === favoritePaths().length) return;
		setFavoritePaths(remaining);
		await saveFavorites(remaining);
		await loadFavorites();
	};

	const handleRefresh = async () => {
		const anchorIndex = selectedIndex();
		const anchor = anchorIndex != null ? entries()[anchorIndex]?.path : null;
		if (!(await loadDirectory(currentPath()))) return;
		if (anchor != null) {
			const idx = entries().findIndex((entry) => entry.path === anchor);
			if (idx >= 0) setSelectedIndex(idx);
		}
	};

	const handleRenameSubmit = async (newName: string) => {
		const target = renameTarget();
		if (!target) return;
		const renamed = await renameEntry(target.path, newName);
		setRenameTarget(null);
		void emitDatabasesChanged({
			deletedPaths: [],
			renamedPaths: [{ from: target.path, to: renamed.path }],
		});
		await loadDirectory(currentPath());
		const idx = entries().findIndex((entry) => entry.path === renamed.path);
		if (idx >= 0) setSelectedIndex(idx);
		if (favoritePaths().includes(target.path)) {
			const updated = favoritePaths().map((path) =>
				path === target.path ? renamed.path : path,
			);
			setFavoritePaths(updated);
			await saveFavorites(updated);
			await loadFavorites();
		}
	};

	const handleDelete = async (targets?: FsEntry[]) => {
		const selected = targets ?? currentSelection();
		if (selected.length === 0) return;
		closeContextMenu();
		closeEmptyContextMenu();
		const paths = selected.map((item) => item.path);
		try {
			const report = await trashEntries(paths);
			if (report.succeeded.length > 0) {
				void emitDatabasesChanged({
					deletedPaths: selected
						.filter(
							(item) =>
								isGameEntry(item) && report.succeeded.includes(item.path),
						)
						.map((item) => item.path),
					renamedPaths: [],
				});
				await loadDirectory(currentPath());
				await pruneFavorites(report.succeeded);
				showSuccess(
					"Moved to trash",
					`Moved ${report.succeeded.length} ${pluralize(report.succeeded.length, "item")} to the trash.`,
				);
			}
			const blocked = report.failed.filter((failure) =>
				failure.message.includes("not empty"),
			);
			const rest = report.failed.filter(
				(failure) => !failure.message.includes("not empty"),
			);
			if (blocked.length > 0) {
				showError(
					"Folder is not empty",
					blocked.map((failure) => failure.message).join("\n"),
				);
			}
			if (rest.length > 0) {
				// The trash is unavailable or refused these entries; fall back to
				// an explicit permanent-deletion confirmation.
				const failedLabels = selected
					.filter((item) => rest.some((failure) => failure.path === item.path))
					.map((item) => item.name);
				setDeleteConfirm({
					paths: rest.map((failure) => failure.path),
					labels: failedLabels,
				});
			}
		} catch (e) {
			showError("Delete failed", extractError(e).message);
		}
	};

	const confirmPermanentDelete = async () => {
		const pending = deleteConfirm();
		if (!pending || deleting()) return;
		setDeleting(true);
		try {
			const report = await deleteEntries(pending.paths);
			setDeleting(false);
			setDeleteConfirm(null);
			if (report.failed.length > 0) {
				showError(
					"Delete failed",
					report.failed.map((failure) => failure.message).join("\n"),
				);
			}
			if (report.succeeded.length > 0) {
				// Consumers only react to paths they hold open, which are always
				// chess databases, so the raw succeeded paths are sufficient here.
				void emitDatabasesChanged({
					deletedPaths: report.succeeded,
					renamedPaths: [],
				});
				await loadDirectory(currentPath());
				await pruneFavorites(report.succeeded);
				showSuccess(
					"Deleted",
					`Permanently deleted ${report.succeeded.length} ${pluralize(report.succeeded.length, "item")}.`,
				);
			}
		} catch (e) {
			setDeleting(false);
			showError("Delete failed", extractError(e).message);
		}
	};

	const performMove = async (paths: string[], destinationDir: string) => {
		try {
			const report = await moveEntries(paths, destinationDir);
			await loadDirectory(currentPath());
			if (report.moved.length > 0) {
				const idx = entries().findIndex(
					(entry) => entry.path === report.moved[0].path,
				);
				if (idx >= 0) setSelectedIndex(idx);
				const failedSet = new Set(report.failed.map((failure) => failure.path));
				const movedSources = paths.filter((path) => !failedSet.has(path));
				let favoritesChanged = false;
				const updated = favoritePaths().map((favorite) => {
					if (!movedSources.includes(favorite)) return favorite;
					const base = favorite.substring(favorite.lastIndexOf("/") + 1);
					favoritesChanged = true;
					return `${destinationDir.replace(/\/$/, "")}/${base}`;
				});
				if (favoritesChanged) {
					setFavoritePaths(updated);
					await saveFavorites(updated);
					await loadFavorites();
				}
				const renamedPaths = report.moved.map((moved) => {
					const base = moved.path.substring(moved.path.lastIndexOf("/") + 1);
					const from =
						movedSources.find(
							(source) =>
								source.substring(source.lastIndexOf("/") + 1) === base,
						) ?? moved.path;
					return { from, to: moved.path };
				});
				void emitDatabasesChanged({ deletedPaths: [], renamedPaths });
				showSuccess(
					"Moved",
					`Moved ${report.moved.length} ${pluralize(report.moved.length, "item")}.`,
				);
			}
			if (report.failed.length > 0) {
				showError(
					"Move incomplete",
					report.failed.map((failure) => failure.message).join("\n"),
				);
			}
		} catch (e) {
			showError("Move failed", extractError(e).message);
		}
	};

	const isMultiSelected = (index: number) => selectedIndices().has(index);
	let favoritesRef: HTMLDivElement | undefined;
	let entryListRef: HTMLDivElement | undefined;

	const explorerOwnsFocus = (e: KeyboardEvent | Event) =>
		(e.target as HTMLElement | null)?.closest(".entry-list") != null;
	const favoritesOwnsFocus = (e: KeyboardEvent | Event) =>
		(e.target as HTMLElement | null)?.closest(".favorites-list") != null;

	const selectNext = () => {
		const current = selectedIndex();
		const items = entries();
		if (items.length === 0) return;
		const next = current === null ? 0 : Math.min(current + 1, items.length - 1);
		setSelectedIndex(next);
		setLastClickedIndex(next);
		setLastExtendedIndex(null);
	};
	const selectPrevious = () => {
		const current = selectedIndex();
		const items = entries();
		if (items.length === 0) return;
		const next = current === null ? items.length - 1 : Math.max(current - 1, 0);
		setSelectedIndex(next);
		setLastClickedIndex(next);
		setLastExtendedIndex(null);
	};
	const selectFavorite = (direction: "next" | "previous") => {
		const items = favorites();
		if (items.length === 0) return;
		const current = items.findIndex(
			(entry) => entry.path === selectedFavoritePath(),
		);
		const next =
			current < 0
				? direction === "next"
					? 0
					: items.length - 1
				: direction === "next"
					? Math.min(current + 1, items.length - 1)
					: Math.max(current - 1, 0);
		setSelectedFavoritePath(items[next].path);
	};
	const selectTopVisibleEntry = () => {
		const container = entryListRef;
		const items = entries();
		if (!container || items.length === 0) {
			container?.focus();
			return;
		}
		const top = container.getBoundingClientRect().top;
		const rows = [...container.querySelectorAll<HTMLElement>(".list-row")];
		const visibleIndex = rows.findIndex(
			(row) => row.getBoundingClientRect().bottom > top,
		);
		handleSelect(visibleIndex >= 0 ? visibleIndex : 0);
		container.focus();
	};
	const extendSelection = (direction: "down" | "up") => {
		const items = entries();
		if (items.length === 0) return;
		const anchor = lastClickedIndex();
		if (anchor == null) return;
		const current = lastExtendedIndex() ?? anchor;
		const next =
			direction === "down"
				? Math.min(current + 1, items.length - 1)
				: Math.max(current - 1, 0);
		if (next === current && lastExtendedIndex() != null) return;
		const start = Math.min(anchor, next);
		const end = Math.max(anchor, next);
		const selected = new Set<number>();
		for (let index = start; index <= end; index++) {
			const entry = items[index];
			if (
				entry?.entry_type === "database" ||
				entry?.entry_type === "pgn_file"
			) {
				selected.add(index);
			}
		}
		setSelectedIndices(selected);
		setLastExtendedIndex(next);
		containerScrollToEntry(next);
	};
	const containerScrollToEntry = (index: number) => {
		entryListRef
			?.querySelectorAll<HTMLElement>(".list-row")
			[index]?.scrollIntoView({ block: "nearest" });
	};
	const selectAll = () => {
		const allDbIndices = new Set<number>();
		for (let i = 0; i < entries().length; i++) {
			const entry = entries()[i];
			if (entry.entry_type === "database" || entry.entry_type === "pgn_file")
				allDbIndices.add(i);
		}
		setSelectedIndices(allDbIndices);
	};
	useAction({
		id: "explorer.select-next",
		when: explorerOwnsFocus,
		run: selectNext,
	});
	useAction({
		id: "explorer.select-previous",
		when: explorerOwnsFocus,
		run: selectPrevious,
	});
	useAction({
		id: "explorer.favorite-select-next",
		when: favoritesOwnsFocus,
		run: () => selectFavorite("next"),
	});
	useAction({
		id: "explorer.favorite-select-previous",
		when: favoritesOwnsFocus,
		run: () => selectFavorite("previous"),
	});
	useAction({
		id: "explorer.extend-selection-down",
		when: explorerOwnsFocus,
		run: () => extendSelection("down"),
	});
	useAction({
		id: "explorer.extend-selection-up",
		when: explorerOwnsFocus,
		run: () => extendSelection("up"),
	});
	useAction({
		id: "explorer.activate",
		when: (e) => favoritesOwnsFocus(e) && selectedFavoritePath() !== null,
		run: () => {
			const entry = favorites().find(
				(item) => item.path === selectedFavoritePath(),
			);
			if (entry) void handleActivate(entry);
		},
	});
	useAction({
		id: "explorer.activate",
		when: (e) =>
			explorerOwnsFocus(e) &&
			selectedIndex() !== null &&
			!!entries()[selectedIndex()!],
		run: (ctx) => {
			const entry = (ctx as FsEntry | undefined) ?? entries()[selectedIndex()!];
			if (entry) void handleActivate(entry);
		},
	});
	useAction({
		id: "explorer.clear-selection",
		when: explorerOwnsFocus,
		run: handleClearSelection,
	});
	useAction({
		id: "explorer.select-all",
		when: explorerOwnsFocus,
		run: selectAll,
	});

	const isRoot = () => parentPath(currentPath()) === currentPath();
	const deleteEnabled = () => currentSelection().length > 0;
	const renameEnabled = () => currentSelection().length === 1;

	useAction({
		id: "explorer.navigate-back",
		when: (event) => {
			const target = event.target as HTMLElement | null;
			return (
				pathHistory().length > 0 &&
				target?.closest("input, textarea, [contenteditable='true']") == null
			);
		},
		run: handleBack,
	});
	useAction({
		id: "explorer.go-up",
		when: () => !isRoot(),
		run: handleUp,
	});

	const isFavorite = (path: string) => favoritePaths().includes(path);

	const getContextMenuEntries = (): FsEntry[] => {
		const menuEntry = contextMenu()?.entry;
		if (!menuEntry) return [];
		const multi = selectedIndices();
		if (multi.size > 0) {
			const selectedEntries: FsEntry[] = [];
			for (const idx of multi) {
				const entry = entries()[idx];
				if (
					entry &&
					(entry.entry_type === "database" || entry.entry_type === "pgn_file")
				) {
					selectedEntries.push(entry);
				}
			}
			if (
				menuEntry.entry_type === "database" ||
				menuEntry.entry_type === "pgn_file"
			) {
				if (!selectedEntries.some((e) => e.path === menuEntry.path)) {
					selectedEntries.push(menuEntry);
				}
			}
			return selectedEntries;
		}
		return [menuEntry];
	};

	const toggleFavoriteBatch = async (batch: FsEntry[]) => {
		closeContextMenu();
		if (batch.length === 0) return;
		const current = favoritePaths();
		const paths = batch.map((e) => e.path);
		const favCount = paths.filter((p) => current.includes(p)).length;
		const nonFavCount = paths.filter((p) => !current.includes(p)).length;
		let updated: string[];
		if (favCount === 0) {
			updated = [...current, ...paths];
		} else if (nonFavCount === 0) {
			updated = current.filter((p) => !paths.includes(p));
		} else {
			updated = [...current, ...paths.filter((p) => !current.includes(p))];
		}
		setFavoritePaths(updated);
		await saveFavorites(updated);
		await loadFavorites();
	};

	const handleContextMenu = (entry: FsEntry, e: MouseEvent) => {
		e.preventDefault();
		setContextMenu({ x: e.clientX, y: e.clientY, entry });
	};

	const handleClipboardContextMenu = (e: MouseEvent) => {
		e.preventDefault();
		setClipboardContextMenu({ x: e.clientX, y: e.clientY });
	};

	const handleEmptyContextMenu = (e: MouseEvent) => {
		e.preventDefault();
		setContextMenu(null);
		setEmptyContextMenu({ x: e.clientX, y: e.clientY });
	};

	const closeContextMenu = () => setContextMenu(null);
	const closeClipboardContextMenu = () => setClipboardContextMenu(null);
	const closeEmptyContextMenu = () => setEmptyContextMenu(null);

	const updateExplorerSort = (
		sortBy: ExplorerSortBy,
		direction = sortConfig().direction,
	) => {
		const next: ExplorerSortConfig = { sortBy, direction };
		setSortConfig(next);
		setEntries((current) => sortEntries(current, next));
		closeEmptyContextMenu();
		void configStore.save({ explorerSort: next }).catch(() => {});
	};

	useAction({ id: "app.open-settings", run: () => setSettingsOpen(true) });
	useAction({
		id: "explorer.open-clipboard",
		run: () => props.onClipboardOpen?.(),
	});
	useAction({
		id: "explorer.focus-favorites",
		run: () => {
			setSelectedFavoritePath(favorites()[0]?.path ?? null);
			favoritesRef?.focus();
		},
	});
	useAction({ id: "explorer.focus-items", run: selectTopVisibleEntry });
	useAction({
		id: "explorer.new-database",
		run: () => {
			closeEmptyContextMenu();
			setNewDbOpen(true);
		},
	});
	useAction({
		id: "explorer.new-pgn-database",
		run: () => {
			closeEmptyContextMenu();
			setNewPgnOpen(true);
		},
	});
	useAction({
		id: "explorer.new-folder",
		run: () => {
			closeEmptyContextMenu();
			setNewFolderOpen(true);
		},
	});
	useAction({
		id: "explorer.open-new-window",
		run: (ctx) => {
			const entry = (ctx as FsEntry | undefined) ?? contextMenu()?.entry;
			if (!entry) return;
			closeContextMenu();
			handleOpenInWindow(entry);
		},
	});
	useAction({
		id: "explorer.purge-deleted",
		run: (ctx) => {
			const entry = (ctx as FsEntry | undefined) ?? contextMenu()?.entry;
			if (!entry) return;
			closeContextMenu();
			setPurgeTarget({ entry, state: "confirm", error: null });
		},
	});
	useAction({
		id: "explorer.toggle-favorite",
		run: (ctx) =>
			void toggleFavoriteBatch(
				(ctx as FsEntry[] | undefined) ?? getContextMenuEntries(),
			),
	});
	useAction({
		id: "explorer.open-properties",
		run: (ctx) => {
			const entry = (ctx as FsEntry | undefined) ?? contextMenu()?.entry;
			if (!entry) return;
			closeContextMenu();
			setPropertiesEntry(entry);
		},
	});
	useAction({
		id: "explorer.sort-by-name",
		run: () => updateExplorerSort("name"),
	});
	useAction({
		id: "explorer.sort-by-type",
		run: () => updateExplorerSort("type"),
	});
	useAction({
		id: "explorer.sort-by-size",
		run: () => updateExplorerSort("size"),
	});
	useAction({
		id: "explorer.sort-ascending",
		run: () => updateExplorerSort(sortConfig().sortBy, "asc"),
	});
	useAction({
		id: "explorer.sort-descending",
		run: () => updateExplorerSort(sortConfig().sortBy, "desc"),
	});
	useAction({
		id: "explorer.refresh",
		run: () => void handleRefresh(),
	});
	useAction({
		id: "explorer.delete",
		when: (e) => explorerOwnsFocus(e) && currentSelection().length > 0,
		run: (ctx) => void handleDelete(ctx as FsEntry[] | undefined),
	});
	useAction({
		id: "explorer.rename",
		when: (e) => explorerOwnsFocus(e) && currentSelection().length === 1,
		run: (ctx) => {
			const batch = (ctx as FsEntry[] | undefined) ?? currentSelection();
			if (batch.length !== 1) return;
			closeContextMenu();
			setRenameTarget(batch[0]);
		},
	});

	createEffect(() => {
		if (props.activeDbPath == null) {
			setSelectedIndex(null);
			setLastClickedIndex(null);
		}
	});

	return (
		<div class="file-explorer">
			<button
				type="button"
				class="file-explorer__clipboard"
				classList={{
					"file-explorer__clipboard--active": props.activeClipboard,
				}}
				onClick={props.onClipboardOpen}
				onDblClick={handleOpenClipboard}
				onContextMenu={handleClipboardContextMenu}
				title="Open the clipboard database"
			>
				<span class="file-explorer__clipboard-icon">
					<ClipboardIcon size={toolbarIconSize(14)} />
				</span>
				<span class="file-explorer__clipboard-name">Clipboard</span>
			</button>
			<Show when={clipboardContextMenu()}>
				{(menu) => (
					<ContextMenu
						x={menu().x}
						y={menu().y}
						onClose={closeClipboardContextMenu}
						class="clipboard-context-menu"
					>
						<button
							type="button"
							class="context-menu__item"
							onClick={() => {
								closeClipboardContextMenu();
								handleOpenClipboard();
							}}
						>
							<span class="context-menu__item-icon">
								<ExternalLinkIcon size={14} />
							</span>
							<span class="context-menu__item-label">Open in new window</span>
						</button>
					</ContextMenu>
				)}
			</Show>
			<Separator class="file-explorer__separator" />
			<FavoritesList
				favorites={favorites()}
				selectedPath={selectedFavoritePath()}
				activePath={props.activeDbPath}
				dragOverPath={dragOverPath()}
				onActivate={handleActivate}
				onOpenInWindow={handleOpenInWindow}
				onContextMenu={handleContextMenu}
				onDragOver={handleDragEnter}
				onDragEnter={handleDragEnter}
				onDragLeave={handleDragLeave}
				onDrop={handleDrop}
				onDragStart={handleSourceDragStart}
				onDragEnd={handleDragEnd}
				draggingPath={draggingPath()}
				onContainerRef={(element) => {
					favoritesRef = element;
				}}
			/>
			<Separator class="file-explorer__separator" />
			<AddressBar
				path={currentPath()}
				error={error()}
				onNavigate={handleNavigate}
				onBack={() => dispatch("explorer.navigate-back")}
				backDisabled={pathHistory().length === 0}
				onUp={() => dispatch("explorer.go-up")}
				upDisabled={isRoot()}
				onRefresh={() => dispatch("explorer.refresh")}
			/>
			<Separator class="file-explorer__separator" />
			<Show when={error()}>
				<StatusMessage variant="danger" class="file-explorer__error">
					{error()}
				</StatusMessage>
			</Show>
			<EntryList
				entries={entries()}
				selectedIndex={selectedIndex()}
				activePath={props.activeDbPath}
				onSelect={handleSelect}
				onActivate={(entry) => dispatch("explorer.activate", entry)}
				onOpenInWindow={(entry) => dispatch("explorer.open-new-window", entry)}
				onClearSelection={handleClearSelection}
				onContextMenu={handleContextMenu}
				onEmptyContextMenu={handleEmptyContextMenu}
				onMultiSelect={handleMultiSelect}
				onRangeSelect={handleRangeSelect}
				multiSelected={isMultiSelected}
				onDragStart={handleSourceDragStart}
				onDragEnd={handleDragEnd}
				onDragOver={handleDragEnter}
				onDragEnter={handleDragEnter}
				onDragLeave={handleDragLeave}
				onDrop={handleDrop}
				dragOverPath={dragOverPath()}
				draggingPath={draggingPath()}
				onContainerRef={(element) => {
					entryListRef = element;
				}}
			/>
			<Show when={emptyContextMenu()}>
				{(menu) => (
					<ContextMenu
						x={menu().x}
						y={menu().y}
						onClose={closeEmptyContextMenu}
					>
						<button
							type="button"
							class="context-menu__item"
							onClick={() => {
								dispatch("explorer.new-database");
							}}
						>
							<span class="context-menu__item-icon">
								<DatabaseIcon size={14} />
							</span>
							<span class="context-menu__item-label">New database</span>
						</button>
						<button
							type="button"
							class="context-menu__item"
							onClick={() => {
								dispatch("explorer.new-pgn-database");
							}}
						>
							<span class="context-menu__item-icon">
								<PgnFileIcon size={14} />
							</span>
							<span class="context-menu__item-label">New PGN database</span>
						</button>
						<button
							type="button"
							class="context-menu__item"
							onClick={() => {
								dispatch("explorer.new-folder");
							}}
						>
							<span class="context-menu__item-icon">
								<DirectoryIcon size={14} />
							</span>
							<span class="context-menu__item-label">New folder</span>
						</button>
						<div class="context-menu__separator" />
						<button
							type="button"
							class="context-menu__item"
							onClick={() => dispatch("explorer.refresh")}
						>
							<span class="context-menu__item-icon">
								<RefreshIcon size={14} />
							</span>
							<span class="context-menu__item-label">Refresh</span>
						</button>
						<div class="context-menu__separator" />
						<For
							each={
								[
									["name", "Name"],
									["type", "Type"],
									["size", "File size"],
								] as [ExplorerSortBy, string][]
							}
						>
							{([sortBy, label]) => (
								<button
									type="button"
									class="context-menu__item"
									onClick={() =>
										dispatch(
											`explorer.sort-by-${sortBy}` as
												| "explorer.sort-by-name"
												| "explorer.sort-by-type"
												| "explorer.sort-by-size",
										)
									}
								>
									<span class="context-menu__item-icon">
										<SortIcon size={14} />
									</span>
									<span class="context-menu__item-label">
										{sortConfig().sortBy === sortBy ? "[x] " : "    "}Sort by{" "}
										{label}
									</span>
								</button>
							)}
						</For>
						<div class="context-menu__separator" />
						<button
							type="button"
							class="context-menu__item"
							onClick={() => dispatch("explorer.sort-ascending")}
						>
							<span class="context-menu__item-icon">
								<ArrowUpIcon size={14} />
							</span>
							<span class="context-menu__item-label">
								{sortConfig().direction === "asc" ? "[x] " : "    "}Ascending
							</span>
						</button>
						<button
							type="button"
							class="context-menu__item"
							onClick={() => dispatch("explorer.sort-descending")}
						>
							<span class="context-menu__item-icon">
								<ArrowDownIcon size={14} />
							</span>
							<span class="context-menu__item-label">
								{sortConfig().direction === "desc" ? "[x] " : "    "}Descending
							</span>
						</button>
					</ContextMenu>
				)}
			</Show>
			<Show when={contextMenu()}>
				{(menu) => (
					<ContextMenu x={menu().x} y={menu().y} onClose={closeContextMenu}>
						<Show
							when={
								menu().entry.entry_type === "database" ||
								menu().entry.entry_type === "pgn_file"
							}
						>
							<button
								class="context-menu__item"
								onClick={() => {
									dispatch("explorer.open-new-window", menu().entry);
								}}
							>
								<span class="context-menu__item-icon">
									<ExternalLinkIcon size={14} />
								</span>
								<span class="context-menu__item-label">Open in new window</span>
							</button>
						</Show>
						<Show when={menu().entry.entry_type === "database"}>
							<button
								class="context-menu__item"
								onClick={() => {
									dispatch("explorer.purge-deleted", menu().entry);
								}}
							>
								<span class="context-menu__item-icon">
									<EraserIcon size={14} />
								</span>
								<span class="context-menu__item-label">
									Remove deleted games
								</span>
							</button>
						</Show>
						<button
							class="context-menu__item"
							onClick={() =>
								dispatch("explorer.toggle-favorite", getContextMenuEntries())
							}
						>
							<span class="context-menu__item-icon">
								<StarIcon size={14} />
							</span>
							<span class="context-menu__item-label">
								{(() => {
									const entries = getContextMenuEntries();
									if (entries.length <= 1) {
										return isFavorite(entries[0]?.path)
											? "Remove from favorites"
											: "Add to favorites";
									}
									const favCount = entries.filter((e) =>
										isFavorite(e.path),
									).length;
									const nonFavCount = entries.length - favCount;
									if (favCount === 0)
										return `Add to favorites (${entries.length})`;
									if (nonFavCount === 0)
										return `Remove from favorites (${entries.length})`;
									return `Add to favorites (${nonFavCount})`;
								})()}
							</span>
						</button>
						<Show when={getContextMenuEntries().length === 1}>
							<button
								type="button"
								class="context-menu__item"
								onClick={() => dispatch("explorer.rename", [menu().entry])}
							>
								<span class="context-menu__item-icon">
									<EditIcon size={14} />
								</span>
								<span class="context-menu__item-label">Rename</span>
							</button>
						</Show>
						<button
							type="button"
							class="context-menu__item"
							onClick={() =>
								dispatch("explorer.delete", getContextMenuEntries())
							}
						>
							<span class="context-menu__item-icon">
								<DeleteIcon size={14} />
							</span>
							<span class="context-menu__item-label">
								{(() => {
									const count = getContextMenuEntries().length;
									return count > 1 ? `Delete (${count})` : "Delete";
								})()}
							</span>
						</button>
						<Show
							when={
								menu().entry.entry_type === "database" ||
								menu().entry.entry_type === "pgn_file"
							}
						>
							<button
								class="context-menu__item"
								onClick={() => {
									dispatch("explorer.open-properties", menu().entry);
								}}
							>
								<span class="context-menu__item-icon">
									<InfoIcon size={14} />
								</span>
								<span class="context-menu__item-label">Properties</span>
							</button>
						</Show>
					</ContextMenu>
				)}
			</Show>
			<Show when={importDialog()}>
				{(dlg) => (
					<ImportDialog
						dbName={dlg().dbName}
						pgnFiles={dlg().pgnFiles}
						state={importDialogState()}
						result={importResult() ?? undefined}
						error={importError() ?? undefined}
						progress={importProgress() ?? undefined}
						onConfirm={handleImportConfirm}
						onClose={handleImportClose}
						onAbort={handleImportAbort}
					/>
				)}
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
			<Show when={propertiesEntry()}>
				{(entry) => (
					<PropertiesDialog
						path={entry().path}
						onClose={() => setPropertiesEntry(null)}
					/>
				)}
			</Show>
			<Show when={purgeTarget()}>
				{(target) => (
					<PurgeDialog
						dbName={target().entry.name}
						state={target().state}
						error={target().error}
						onConfirm={handlePurge}
						onCancel={() => setPurgeTarget(null)}
					/>
				)}
			</Show>
			<Toolbar class="file-explorer__toolbar">
				<div class="file-explorer__toolbar-section">
					<IconButton
						title="New database"
						onClick={() => dispatch("explorer.new-database")}
					>
						<DatabaseIcon size={toolbarIconSize(16)} />
					</IconButton>
					<IconButton
						title="New PGN database"
						onClick={() => dispatch("explorer.new-pgn-database")}
					>
						<PgnFileIcon size={toolbarIconSize(16)} />
					</IconButton>
					<IconButton
						title="New folder"
						onClick={() => dispatch("explorer.new-folder")}
					>
						<DirectoryIcon size={toolbarIconSize(16)} />
					</IconButton>
					<IconButton
						title="Rename"
						disabled={!renameEnabled()}
						onClick={() => dispatch("explorer.rename")}
					>
						<EditIcon size={toolbarIconSize(16)} />
					</IconButton>
					<IconButton
						title="Delete"
						disabled={!deleteEnabled()}
						onClick={() => dispatch("explorer.delete")}
					>
						<DeleteIcon size={toolbarIconSize(16)} />
					</IconButton>
				</div>
				<div class="file-explorer__toolbar-section">
					<IconButton
						title="Settings"
						onClick={() => dispatch("app.open-settings")}
					>
						<GearIcon size={toolbarIconSize(16)} />
					</IconButton>
				</div>
			</Toolbar>
			<Show when={newDbOpen()}>
				<NameInputDialog
					title="New database"
					submitLabel="Create"
					submittingLabel="Creating..."
					placeholder="database name"
					path={currentPath()}
					onCreate={handleCreateDatabase}
					onClose={() => setNewDbOpen(false)}
				/>
			</Show>
			<Show when={newPgnOpen()}>
				<NameInputDialog
					title="New PGN database"
					submitLabel="Create"
					submittingLabel="Creating..."
					placeholder="pgn file name"
					path={currentPath()}
					onCreate={handleCreatePgnDatabase}
					onClose={() => setNewPgnOpen(false)}
				/>
			</Show>
			<Show when={newFolderOpen()}>
				<NameInputDialog
					title="New folder"
					submitLabel="Create"
					submittingLabel="Creating..."
					placeholder="folder name"
					path={currentPath()}
					onCreate={handleCreateFolder}
					onClose={() => setNewFolderOpen(false)}
				/>
			</Show>
			<Show when={renameTarget()}>
				{(target) => (
					<NameInputDialog
						title="Rename"
						submitLabel="Rename"
						submittingLabel="Renaming..."
						placeholder="new name"
						initialValue={target().name}
						onCreate={handleRenameSubmit}
						onClose={() => setRenameTarget(null)}
					/>
				)}
			</Show>
			<Show when={deleteConfirm()}>
				{(pending) => (
					<ConfirmDialog
						title="Delete permanently?"
						message={
							<>
								Moving to the trash is not available here. Permanently delete{" "}
								<strong>{formatDeleteLabels(pending().labels)}</strong>? This
								action cannot be undone.
							</>
						}
						confirmLabel="Delete permanently"
						busy={deleting()}
						busyTitle="Deleting..."
						danger
						onConfirm={confirmPermanentDelete}
						onCancel={() => setDeleteConfirm(null)}
					/>
				)}
			</Show>
			<Show when={settingsOpen()}>
				<SettingsModal onClose={() => setSettingsOpen(false)} />
			</Show>
		</div>
	);
}
