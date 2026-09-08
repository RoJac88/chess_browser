import { Separator } from "@kobalte/core/separator";
import { createEffect, createSignal, onMount, Show } from "solid-js";
import { useAction, useDispatch } from "../actions";
import { events } from "../bindings";
import type {
	ExplorerSortBy,
	ExplorerSortConfig,
	FavoriteEntry,
	FsEntry,
	OpenDatabase,
	PinnedFolderEntry,
} from "../commands";
import {
	createDatabase,
	createFolder,
	createMaintenanceTask,
	createPgnDatabase,
	deleteEntries,
	extractError,
	getDefaultDirectory,
	listDirectory,
	moveEntries,
	renameEntry,
	resolveFavorites,
	resolvePinnedFolders,
	trashEntries,
} from "../commands";
import { emitDatabasesChanged } from "../fsEvents";
import {
	readFileMovePaths,
	readGameTransfer,
	setFileMove,
	setGameTransfer as setTransferPayload,
} from "../gameTransfer";
import { useTauriEvent } from "../lib/composables";
import {
	DEFAULT_EXPLORER_SORT,
	sortEntries,
	validExplorerSort,
} from "../lib/explorer";
import {
	isExternalFileDrop,
	resolveDropPathsOrNotify,
	runExternalDropTask,
	snapshotExternalDrop,
} from "../lib/externalDrop";
import { runGameTransferTask } from "../lib/gameTransferTasks";
import { showError, showSuccess } from "../notify";
import { useConfig } from "../stores/configStore";
import { openTasksTab, useTasks } from "../stores/tasksStore";
import { toolbarIconSize } from "../uiPreferences";
import {
	hashString,
	loadLastOpenedDir,
	normalizeExplorerPath,
	parentPath,
	pluralize,
	saveLastOpenedDir,
} from "../utils";
import { openOrFocusWindow } from "../webview";
import { AddressBar } from "./AddressBar";
import { EntryList } from "./EntryList";
import { FavoritesList } from "./FavoritesList";
import { ExplorerHeader } from "./FileExplorer/ExplorerHeader";
import { ExplorerSortMenu } from "./FileExplorer/ExplorerSortMenu";
import { FileExplorerDialogs } from "./FileExplorer/FileExplorerDialogs";
import { isGameEntry } from "./FileExplorer/gameEntry";
import { useExplorerSelection } from "./FileExplorer/useExplorerSelection";
import {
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
	PinIcon,
	StarIcon,
} from "./icons";
import { ContextMenu } from "./ui/ContextMenu";
import { IconButton } from "./ui/IconButton";
import { StatusMessage } from "./ui/StatusMessage";
import { Toolbar } from "./ui/Toolbar";
import "./FileExplorer.css";

const FALLBACK_PATH = "/";
const MAX_PATH_HISTORY = 50;

interface FileExplorerProps {
	onDatabaseOpen?: (db: OpenDatabase) => void;
	activeDbPath?: string | null;
	onClipboardOpen?: () => void;
	activeClipboard?: boolean;
}

export function FileExplorer(props: FileExplorerProps) {
	const dispatch = useDispatch();
	const { busyPaths, isPathBusy: isDbBusy } = useTasks();
	const configStore = useConfig();
	const [currentPath, setCurrentPath] = createSignal(FALLBACK_PATH);
	const [pathHistory, setPathHistory] = createSignal<string[]>([]);
	const [entries, setEntries] = createSignal<FsEntry[]>([]);
	const [sortConfig, setSortConfig] = createSignal<ExplorerSortConfig>(
		DEFAULT_EXPLORER_SORT,
	);
	const [error, setError] = createSignal<string | null>(null);
	// Bumped when a listing fails so the address bar reverts to the cwd.
	const [inputResetToken, setInputResetToken] = createSignal(0);
	const [favorites, setFavorites] = createSignal<FavoriteEntry[]>([]);
	const [favoritePaths, setFavoritePaths] = createSignal<string[]>([]);
	const [pinnedEntries, setPinnedEntries] = createSignal<PinnedFolderEntry[]>(
		[],
	);
	const [pinnedPaths, setPinnedPaths] = createSignal<string[]>([]);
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
	const [dragOverPath, setDragOverPath] = createSignal<string | null>(null);
	const [draggingPath, setDraggingPath] = createSignal<string | null>(null);
	const [transferPending, setTransferPending] = createSignal(false);
	const selection = useExplorerSelection({
		entries,
		favorites,
		selectedFavoritePath,
		setSelectedFavoritePath,
	});
	const {
		selectedIndex,
		setSelectedIndex,
		selectedIndices,
		clearExplorerSelection,
		handleSelect,
		handleMultiSelect,
		handleRangeSelect,
		isMultiSelected,
		selectTopVisibleEntry,
		explorerOwnsFocus,
	} = selection;
	let favoritesInitialized = false;
	const [purgeTarget, setPurgeTarget] = createSignal<FsEntry | null>(null);
	const [renameTarget, setRenameTarget] = createSignal<FsEntry | null>(null);
	const [deleteConfirm, setDeleteConfirm] = createSignal<{
		paths: string[];
		labels: string[];
	} | null>(null);
	const [deleting, setDeleting] = createSignal(false);

	const loadDirectory = async (path: string) => {
		path = normalizeExplorerPath(path);
		setSelectedIndex(null);
		selection.setLastExtendedIndex(null);
		setSelectedFavoritePath(null);
		setError(null);
		try {
			const result = await listDirectory(path);
			// Keep current behavior: hide executable binaries in the main explorer.
			// Pinned folders render in their own top section, so they are
			// filtered out of the main listing to avoid showing them twice.
			const pinned = new Set(pinnedPaths());
			const filtered = result.filter(
				(e) => e.entry_type !== "executable" && !pinned.has(e.path),
			);
			setEntries(sortEntries(filtered, sortConfig()));
		} catch (e) {
			const err = extractError(e);
			setEntries([]);
			setError(err.message);
			showError("Could not open folder", err.message);
			// Revert the address bar to the current directory.
			setInputResetToken((token) => token + 1);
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
		const pinPaths = (config.pinnedFolders || []).map(normalizeExplorerPath);
		setPinnedPaths(pinPaths);
		if (pinPaths.length > 0) {
			void resolvePinnedFolders(pinPaths)
				.then((resolved) => {
					setPinnedEntries(resolved);
					// The initial listing may have loaded before the config
					// arrived; drop any now-pinned folders from the main list.
					const pinned = new Set(pinPaths);
					setEntries((current) =>
						current.filter((entry) => !pinned.has(entry.path)),
					);
				})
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

	const savePinned = async (paths: string[]) => {
		void configStore.save({ pinnedFolders: paths }).catch(() => {});
	};

	const loadPinned = async () => {
		const paths = pinnedPaths();
		if (paths.length > 0) {
			try {
				const resolved = await resolvePinnedFolders(paths);
				setPinnedEntries(resolved);
			} catch {
				setPinnedEntries([]);
			}
		} else {
			setPinnedEntries([]);
		}
	};

	const isPinned = (path: string) => pinnedPaths().includes(path);

	const pinFolder = async (entry: FsEntry) => {
		closeContextMenu();
		if (entry.entry_type !== "directory") return;
		const path = normalizeExplorerPath(entry.path);
		if (isPinned(path)) return;
		const updated = [...pinnedPaths(), path];
		setPinnedPaths(updated);
		// The folder moves to the pinned top section immediately.
		setEntries((current) => current.filter((e) => e.path !== entry.path));
		setSelectedIndex(null);
		await savePinned(updated);
		await loadPinned();
	};

	const unpinFolder = async (path: string) => {
		closeContextMenu();
		if (!isPinned(path)) return;
		const updated = pinnedPaths().filter((p) => p !== path);
		setPinnedPaths(updated);
		setSelectedIndex(null);
		await savePinned(updated);
		await loadPinned();
		// The folder belongs to the main listing again.
		await loadDirectory(currentPath());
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
		path: string;
		code: string;
		message: string;
	}) => {
		const path = payload.path;
		const code = payload.code;
		const message = payload.message;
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

	useTauriEvent(events.databaseOpenFailed, handleDatabaseOpenFailed);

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

	const handleActivate = async (
		entry: FsEntry,
		source?: "favorite" | "explorer",
	) => {
		if (entry.entry_type === "database") {
			clearFavoriteStatus(entry.path);
		}
		if (isGameEntry(entry)) {
			if (source === "favorite") {
				setSelectedFavoritePath(entry.path);
				clearExplorerSelection();
			} else {
				setSelectedFavoritePath(null);
				const idx = entries().findIndex((e) => e.path === entry.path);
				if (idx >= 0) setSelectedIndex(idx);
			}
			props.onDatabaseOpen?.({
				path: entry.path,
				name: entry.name,
				kind:
					entry.entry_type === "database"
						? "chess_browser"
						: entry.entry_type === "chessbase"
							? "chessbase"
							: "pgn",
			});
		} else if (entry.entry_type === "directory") {
			await navigateTo(entry.path);
		}
	};

	/** Pinned folders share the active sort rule with the main listing. */
	const sortedPinned = () => sortEntries(pinnedEntries(), sortConfig());

	const handlePinnedActivate = async (entry: PinnedFolderEntry) => {
		if (entry.status !== "available") return;
		await navigateTo(entry.path);
	};

	const handleOpenClipboard = () => {
		openOrFocusWindow({
			label: "clipboard-db",
			url: "/index.html?format=clipboard",
			title: "Clipboard",
			context: "openClipboardWindow",
			onError: (message) => showError("Failed to open window", message),
		});
	};

	const handleOpenInWindow = (entry: FsEntry) => {
		if (!isGameEntry(entry)) return;
		clearFavoriteStatus(entry.path);
		setSelectedFavoritePath(entry.path);
		const idx = entries().findIndex((e) => e.path === entry.path);
		if (idx >= 0) setSelectedIndex(idx);

		const format =
			entry.entry_type === "chessbase"
				? "&format=chessbase"
				: entry.entry_type === "pgn_file"
					? "&format=pgn"
					: "";
		openOrFocusWindow({
			label: `db-${hashString(entry.path)}`,
			url: `/index.html?db=${encodeURIComponent(entry.path)}${format}`,
			title: entry.name,
			context: "openDatabaseWindow",
			onError: (message) => showError("Failed to open window", message),
		});
	};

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
		const transferable = gameEntries;
		if (transferable.length === 0) return;
		setTransferPayload(e, {
			version: 1,
			sources: transferable.map((item) => ({
				sourceKind:
					item.entry_type === "pgn_file"
						? "pgn"
						: item.entry_type === "chessbase"
							? "chessbase"
							: "chess_browser",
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
		if (
			entry.entry_type === "database" ||
			entry.entry_type === "pgn_file" ||
			entry.entry_type === "chessbase" ||
			entry.entry_type === "directory"
		) {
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
			if (movePaths) {
				e.preventDefault();
				await performMove(movePaths, entry.path);
				return;
			}
			if (isExternalFileDrop(e)) {
				e.preventDefault();
				const paths = await resolveDropPathsOrNotify(snapshotExternalDrop(e));
				if (!paths || paths.length === 0) return;
				await performMove(paths, entry.path);
			}
			return;
		}
		const destinationKind =
			entry.entry_type === "database"
				? "chess_browser"
				: entry.entry_type === "pgn_file"
					? "pgn"
					: null;
		const gameSource = readGameTransfer(e);
		if (gameSource && destinationKind) {
			e.preventDefault();
			// A drop onto the dragged entry itself would re-import a file into
			// itself; ignore such sources and bail when nothing else remains.
			const sources = gameSource.sources.filter(
				(source) => source.sourcePath !== entry.path,
			);
			if (sources.length === 0) return;
			await runGameTransferTask({
				sources,
				destinationKind,
				destinationPath: entry.path,
				destinationPane: null,
				destinationName: entry.name,
				begin: () => {
					if (transferPending()) return false;
					setTransferPending(true);
					return true;
				},
				end: () => setTransferPending(false),
			});
			return;
		}
		if (destinationKind && isExternalFileDrop(e)) {
			e.preventDefault();
			await runExternalDropTask(snapshotExternalDrop(e), {
				destination: {
					kind: destinationKind,
					path: entry.path,
					pane: null,
					name: entry.name,
				},
				selfPath: entry.path,
				begin: () => {
					if (transferPending()) return false;
					setTransferPending(true);
					return true;
				},
				end: () => setTransferPending(false),
			});
		}
	};

	const handlePurgeConfirm = () => {
		const target = purgeTarget();
		if (!target) return;
		void createMaintenanceTask("purge", target.path)
			.then(() => openTasksTab())
			.catch((e) =>
				showError("Could not start purge", extractError(e).message),
			);
		setPurgeTarget(null);
	};

	/** Blocks destructive filesystem operations on busy databases. */
	const busyAmong = (paths: string[]): string | null => {
		for (const path of paths) {
			if (isDbBusy(path)) return path;
		}
		return null;
	};

	const selectCreated = (match: (entry: FsEntry) => boolean) => {
		const idx = entries().findIndex(match);
		if (idx >= 0) setSelectedIndex(idx);
	};

	const handleCreateDatabase = async (name: string) => {
		await createDatabase(currentPath(), name);
		setNewDbOpen(false);
		await loadDirectory(currentPath());
		selectCreated((e) => e.name === name && e.entry_type === "database");
	};

	const handleCreatePgnDatabase = async (name: string) => {
		const entry = await createPgnDatabase(currentPath(), name);
		setNewPgnOpen(false);
		await loadDirectory(currentPath());
		selectCreated((e) => e.path === entry.path);
	};

	const handleCreateFolder = async (name: string) => {
		await createFolder(currentPath(), name);
		setNewFolderOpen(false);
		await loadDirectory(currentPath());
		selectCreated((e) => e.name === name && e.entry_type === "directory");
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

	const prunePinned = async (removedPaths: string[]) => {
		const remaining = pinnedPaths().filter(
			(path) => !removedPaths.includes(path),
		);
		if (remaining.length === pinnedPaths().length) return;
		setPinnedPaths(remaining);
		await savePinned(remaining);
		await loadPinned();
	};

	const handleRefresh = async () => {
		const anchorIndex = selectedIndex();
		const anchor = anchorIndex != null ? entries()[anchorIndex]?.path : null;
		await loadPinned();
		if (!(await loadDirectory(currentPath()))) return;
		if (anchor != null) {
			const idx = entries().findIndex((entry) => entry.path === anchor);
			if (idx >= 0) setSelectedIndex(idx);
		}
	};

	const handleRenameSubmit = async (newName: string) => {
		const target = renameTarget();
		if (!target) return;
		if (isDbBusy(target.path)) {
			showError(
				"Database is busy",
				`${target.name} has a background task running. Wait for it to finish first.`,
			);
			return;
		}
		const renamed = await renameEntry(target.path, newName);
		setRenameTarget(null);
		void emitDatabasesChanged({
			deletedPaths: [],
			renamedPaths: [{ from: target.path, to: renamed.path }],
		});
		// Remap pins before reloading so the renamed folder stays deduped
		// from the main listing when it is pinned.
		if (pinnedPaths().includes(target.path)) {
			const updated = pinnedPaths().map((path) =>
				path === target.path ? renamed.path : path,
			);
			setPinnedPaths(updated);
			await savePinned(updated);
			await loadPinned();
		}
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
		const busyPath = busyAmong(paths);
		if (busyPath != null) {
			const busyName =
				selected.find((item) => item.path === busyPath)?.name ?? busyPath;
			showError(
				"Database is busy",
				`${busyName} has a background task running. Wait for it to finish before deleting.`,
			);
			return;
		}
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
				await prunePinned(report.succeeded);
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
				await prunePinned(report.succeeded);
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
		const busyPath = busyAmong(paths);
		if (busyPath != null) {
			showError(
				"Database is busy",
				"A background task is using a moved database. Wait for it to finish first.",
			);
			return;
		}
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
				const movedPins = pinnedPaths().filter((pin) =>
					movedSources.includes(pin),
				);
				if (movedPins.length > 0) {
					const destination = destinationDir.replace(/\/$/, "");
					const updatedPins = pinnedPaths().map((pin) => {
						if (!movedSources.includes(pin)) return pin;
						const base = pin.substring(pin.lastIndexOf("/") + 1);
						return `${destination}/${base}`;
					});
					setPinnedPaths(updatedPins);
					await savePinned(updatedPins);
					await loadPinned();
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

	let favoritesRef: HTMLDivElement | undefined;

	const isRoot = () => parentPath(currentPath()) === currentPath();
	const deleteEnabled = () => currentSelection().length > 0;
	// ChessBase databases span many companion files; renaming them safely is
	// not supported, so the toolbar button stays disabled for them.
	const canRenameSelection = () =>
		currentSelection().length === 1 &&
		currentSelection()[0].entry_type !== "chessbase";
	const renameEnabled = () => canRenameSelection();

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

	/** True when the context menu targets a pinned folder that is currently
	 * missing or inaccessible: Unpin stays available, but Rename/Delete
	 * would only produce backend errors. */
	const isMenuPinUnavailable = () => {
		const entry = contextMenu()?.entry;
		if (!entry) return false;
		return pinnedEntries().some(
			(pin) => pin.path === entry.path && pin.status !== "available",
		);
	};

	const setReferenceDatabase = async (path: string) => {
		const saved = await configStore.save({ referenceDatabase: path });
		if (saved) {
			showSuccess("Reference database set", path);
		} else {
			showError(
				"Failed to set reference database",
				"Configuration could not be persisted",
			);
		}
	};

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
	// Panes in other windows (e.g. the Book tab asking for a reference
	// database) can request the settings modal cross-window.
	useTauriEvent(events.cbOpenSettings, () => setSettingsOpen(true));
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
		id: "explorer.activate",
		when: (e) =>
			selection.favoritesOwnsFocus(e) && selectedFavoritePath() !== null,
		run: () => {
			const entry = favorites().find(
				(item) => item.path === selectedFavoritePath(),
			);
			if (entry) void handleActivate(entry, "favorite");
		},
	});
	useAction({
		id: "explorer.activate",
		when: (e) =>
			selection.explorerOwnsFocus(e) &&
			selectedIndex() !== null &&
			!!entries()[selectedIndex()!],
		run: (ctx) => {
			const entry = (ctx as FsEntry | undefined) ?? entries()[selectedIndex()!];
			if (entry) void handleActivate(entry, "explorer");
		},
	});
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
			setPurgeTarget(entry);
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
		id: "explorer.pin-folder",
		run: (ctx) => {
			const entry = (ctx as FsEntry | undefined) ?? contextMenu()?.entry;
			if (!entry) return;
			void pinFolder(entry);
		},
	});
	useAction({
		id: "explorer.unpin-folder",
		run: (ctx) => {
			const entry = (ctx as FsEntry | undefined) ?? contextMenu()?.entry;
			if (!entry) return;
			void unpinFolder(entry.path);
		},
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
		id: "explorer.sort-by-mtime",
		run: () => updateExplorerSort("mtime"),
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
		when: (e) => explorerOwnsFocus(e) && canRenameSelection(),
		run: (ctx) => {
			const batch = (ctx as FsEntry[] | undefined) ?? currentSelection();
			if (batch.length !== 1) return;
			closeContextMenu();
			setRenameTarget(batch[0]);
		},
	});

	createEffect(() => {
		if (props.activeDbPath == null) {
			clearExplorerSelection();
			setSelectedFavoritePath(null);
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
				onActivate={(entry) => handleActivate(entry, "favorite")}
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
				revertToken={inputResetToken()}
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
			<ExplorerHeader
				sort={sortConfig()}
				onSort={(key) => {
					const cur = sortConfig();
					const nextDir =
						cur.sortBy === key
							? cur.direction === "asc"
								? "desc"
								: "asc"
							: cur.direction;
					updateExplorerSort(key, nextDir);
				}}
			/>
			<EntryList
				entries={entries()}
				selectedIndex={selectedIndex()}
				activePath={props.activeDbPath}
				pinnedEntries={sortedPinned()}
				currentPath={currentPath()}
				onPinnedActivate={(entry) => void handlePinnedActivate(entry)}
				busyPaths={[...busyPaths()]}
				onSelect={handleSelect}
				onActivate={(entry) => handleActivate(entry, "explorer")}
				onOpenInWindow={(entry) => dispatch("explorer.open-new-window", entry)}
				onClearSelection={clearExplorerSelection}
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
				onContainerRef={selection.setEntryListRef}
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
						<ExplorerSortMenu
							sortConfig={sortConfig()}
							onRefresh={() => dispatch("explorer.refresh")}
							onSortBy={(sortBy) =>
								dispatch(
									`explorer.sort-by-${sortBy}` as
										| "explorer.sort-by-name"
										| "explorer.sort-by-type"
										| "explorer.sort-by-size"
										| "explorer.sort-by-mtime",
								)
							}
							onDirection={(dir) =>
								dispatch(
									dir === "asc"
										? "explorer.sort-ascending"
										: "explorer.sort-descending",
								)
							}
						/>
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
								type="button"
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
								type="button"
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
							<button
								type="button"
								class="context-menu__item"
								disabled={
									configStore.config()?.referenceDatabase === menu().entry.path
								}
								onClick={() => void setReferenceDatabase(menu().entry.path)}
							>
								<span class="context-menu__item-icon">
									<DatabaseIcon size={14} />
								</span>
								<span class="context-menu__item-label">
									{configStore.config()?.referenceDatabase === menu().entry.path
										? "Current reference database"
										: "Set as reference database"}
								</span>
							</button>
						</Show>
						<Show
							when={menu().entry.entry_type === "directory"}
							fallback={
								<button
									type="button"
									class="context-menu__item"
									onClick={() =>
										dispatch(
											"explorer.toggle-favorite",
											getContextMenuEntries(),
										)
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
							}
						>
							<button
								type="button"
								class="context-menu__item"
								onClick={() => {
									if (isPinned(menu().entry.path)) {
										dispatch("explorer.unpin-folder", menu().entry);
									} else {
										dispatch("explorer.pin-folder", menu().entry);
									}
								}}
							>
								<span class="context-menu__item-icon">
									<PinIcon size={14} />
								</span>
								<span class="context-menu__item-label">
									{isPinned(menu().entry.path) ? "Unpin" : "Pin"}
								</span>
							</button>
						</Show>
						<Show
							when={
								getContextMenuEntries().length === 1 &&
								menu().entry.entry_type !== "chessbase"
							}
						>
							<button
								type="button"
								class="context-menu__item"
								disabled={isMenuPinUnavailable()}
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
							disabled={isMenuPinUnavailable()}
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
								menu().entry.entry_type === "pgn_file" ||
								menu().entry.entry_type === "chessbase"
							}
						>
							<button
								type="button"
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
			<FileExplorerDialogs
				propertiesEntry={propertiesEntry()}
				onPropertiesClose={() => setPropertiesEntry(null)}
				purgeTarget={purgeTarget()}
				onPurgeConfirm={handlePurgeConfirm}
				onPurgeCancel={() => setPurgeTarget(null)}
				newDbOpen={newDbOpen()}
				newPgnOpen={newPgnOpen()}
				newFolderOpen={newFolderOpen()}
				currentPath={currentPath()}
				onCreateDatabase={handleCreateDatabase}
				onCreatePgnDatabase={handleCreatePgnDatabase}
				onCreateFolder={handleCreateFolder}
				onNewDbClose={() => setNewDbOpen(false)}
				onNewPgnClose={() => setNewPgnOpen(false)}
				onNewFolderClose={() => setNewFolderOpen(false)}
				renameTarget={renameTarget()}
				onRenameSubmit={handleRenameSubmit}
				onRenameCancel={() => setRenameTarget(null)}
				deleteConfirm={deleteConfirm()}
				deleting={deleting()}
				onConfirmPermanentDelete={confirmPermanentDelete}
				onDeleteCancel={() => setDeleteConfirm(null)}
				settingsOpen={settingsOpen()}
				onSettingsClose={() => setSettingsOpen(false)}
			/>
		</div>
	);
}
