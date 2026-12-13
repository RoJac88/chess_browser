import { type Accessor, createSignal, onMount } from "solid-js";
import type {
	ExplorerSortBy,
	ExplorerSortConfig,
	FsEntry,
} from "../../commands";
import {
	extractError,
	getDefaultDirectory,
	listDirectory,
} from "../../commands";
import {
	DEFAULT_EXPLORER_SORT,
	sortEntries,
	validExplorerSort,
} from "../../lib/explorer";
import { showError } from "../../notify";
import type { useConfig } from "../../stores/configStore";
import {
	loadLastOpenedDir,
	normalizeExplorerPath,
	parentPath,
	saveLastOpenedDir,
} from "../../utils";

const FALLBACK_PATH = "/";
const MAX_PATH_HISTORY = 50;

/**
 * The directory shown in the explorer: current path with back history, its
 * sorted entries (pinned folders excluded, they have their own section),
 * the sort rule, and the listing error. On mount it opens the last used
 * directory, else the configured default, else home.
 */
export function useExplorerListing(options: {
	configStore: ReturnType<typeof useConfig>;
	pinnedPaths: Accessor<string[]>;
	favoritePaths: Accessor<string[]>;
	/** Selection is per listing; cleared before every load. */
	resetSelection: () => void;
	closeEmptyContextMenu: () => void;
}) {
	const { configStore } = options;
	const [currentPath, setCurrentPath] = createSignal(FALLBACK_PATH);
	const [pathHistory, setPathHistory] = createSignal<string[]>([]);
	const [entries, setEntries] = createSignal<FsEntry[]>([]);
	const [sortConfig, setSortConfig] = createSignal<ExplorerSortConfig>(
		DEFAULT_EXPLORER_SORT,
	);
	const [error, setError] = createSignal<string | null>(null);
	// Bumped when a listing fails so the address bar reverts to the cwd.
	const [inputResetToken, setInputResetToken] = createSignal(0);

	const loadDirectory = async (path: string) => {
		path = normalizeExplorerPath(path);
		options.resetSelection();
		setError(null);
		try {
			const result = await listDirectory(path);
			// Keep current behavior: hide executable binaries in the main explorer.
			// Pinned folders render in their own top section, so they are
			// filtered out of the main listing to avoid showing them twice.
			const pinned = new Set(options.pinnedPaths());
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

	const reload = () => loadDirectory(currentPath());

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
		void configStore
			.save({ favorites: options.favoritePaths() })
			.catch(() => {});
		return true;
	};

	const isRoot = () => parentPath(currentPath()) === currentPath();

	const goUp = async () => {
		const parent = parentPath(currentPath());
		if (parent !== currentPath()) {
			await navigateTo(parent);
		}
	};

	const goBack = async () => {
		const history = pathHistory();
		const previousPath = history[history.length - 1];
		if (!previousPath) return;
		if (await navigateTo(previousPath, false)) {
			setPathHistory(history.slice(0, -1));
		}
	};

	const applyConfigSort = (sort: unknown) => {
		if (validExplorerSort(sort)) setSortConfig(sort);
	};

	const updateSort = (
		sortBy: ExplorerSortBy,
		direction = sortConfig().direction,
	) => {
		const next: ExplorerSortConfig = { sortBy, direction };
		setSortConfig(next);
		setEntries((current) => sortEntries(current, next));
		options.closeEmptyContextMenu();
		void configStore.save({ explorerSort: next }).catch(() => {});
	};

	/** Drops entries whose paths match without reloading the directory. */
	const removeEntries = (match: (entry: FsEntry) => boolean) => {
		setEntries((current) => current.filter((entry) => !match(entry)));
	};

	const indexOfPath = (path: string) =>
		entries().findIndex((entry) => entry.path === path);

	return {
		currentPath,
		pathHistory,
		entries,
		sortConfig,
		error,
		inputResetToken,
		loadDirectory,
		reload,
		navigateTo,
		isRoot,
		goUp,
		goBack,
		applyConfigSort,
		updateSort,
		removeEntries,
		indexOfPath,
	};
}
