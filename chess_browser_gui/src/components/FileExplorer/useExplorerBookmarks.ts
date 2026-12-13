import { createSignal } from "solid-js";
import type {
	Config,
	FavoriteEntry,
	FsEntry,
	PinnedFolderEntry,
} from "../../commands";
import { resolveFavorites, resolvePinnedFolders } from "../../commands";
import type { useConfig } from "../../stores/configStore";
import { normalizeExplorerPath } from "../../utils";

/** Path `source` would have after moving into `destinationDir`. */
function movedPath(source: string, destinationDir: string): string {
	const base = source.substring(source.lastIndexOf("/") + 1);
	return `${destinationDir.replace(/\/$/, "")}/${base}`;
}

/**
 * Favorites (databases listed above the explorer) and pinned folders (shown
 * at the top of the listing), persisted in the config. Keeps both in step
 * with renames, moves and deletions made through the explorer.
 */
export function useExplorerBookmarks(options: {
	configStore: ReturnType<typeof useConfig>;
	/** Drops a folder from the main listing once it is pinned. */
	removeFromListing: (path: string) => void;
	/** Reloads the main listing (an unpinned folder belongs there again). */
	reloadListing: () => Promise<unknown>;
	clearSelectedIndex: () => void;
}) {
	const { configStore } = options;
	const [favorites, setFavorites] = createSignal<FavoriteEntry[]>([]);
	const [favoritePaths, setFavoritePaths] = createSignal<string[]>([]);
	const [pinnedEntries, setPinnedEntries] = createSignal<PinnedFolderEntry[]>(
		[],
	);
	const [pinnedPaths, setPinnedPaths] = createSignal<string[]>([]);

	/** Seeds both lists from the first config load. `onPinnedResolved`
	 * gets the pinned paths so the listing can drop them. */
	const initFromConfig = (
		config: Config,
		onPinnedResolved: (pinned: Set<string>) => void,
	) => {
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
					onPinnedResolved(new Set(pinPaths));
				})
				.catch(() => {});
		}
	};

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

	const updateFavorites = async (paths: string[]) => {
		setFavoritePaths(paths);
		await saveFavorites(paths);
		await loadFavorites();
	};

	const updatePinned = async (paths: string[]) => {
		setPinnedPaths(paths);
		await savePinned(paths);
		await loadPinned();
	};

	const isPinned = (path: string) => pinnedPaths().includes(path);
	const isFavorite = (path: string) => favoritePaths().includes(path);

	const pinFolder = async (entry: FsEntry) => {
		if (entry.entry_type !== "directory") return;
		const path = normalizeExplorerPath(entry.path);
		if (isPinned(path)) return;
		const updated = [...pinnedPaths(), path];
		setPinnedPaths(updated);
		// The folder moves to the pinned top section immediately.
		options.removeFromListing(entry.path);
		options.clearSelectedIndex();
		await savePinned(updated);
		await loadPinned();
	};

	const unpinFolder = async (path: string) => {
		if (!isPinned(path)) return;
		const updated = pinnedPaths().filter((p) => p !== path);
		setPinnedPaths(updated);
		options.clearSelectedIndex();
		await savePinned(updated);
		await loadPinned();
		// The folder belongs to the main listing again.
		await options.reloadListing();
	};

	/** Adds all, removes all, or completes a mixed batch of favorites. */
	const toggleFavoriteBatch = async (batch: FsEntry[]) => {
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
		await updateFavorites(updated);
	};

	/** Clears a stale error badge once a favorite opens again. */
	const clearFavoriteStatus = (path: string) => {
		setFavorites((current) =>
			current.map((entry) =>
				entry.path === path
					? { ...entry, status: "available", error: null }
					: entry,
			),
		);
	};

	const markFavoriteFailed = (
		path: string,
		status: FavoriteEntry["status"],
		message: string,
	) => {
		setFavorites((current) =>
			current.map((entry) =>
				entry.path === path ? { ...entry, status, error: message } : entry,
			),
		);
	};

	/** Forgets bookmarks whose targets were deleted. */
	const pruneRemoved = async (removedPaths: string[]) => {
		const remainingFavorites = favoritePaths().filter(
			(path) => !removedPaths.includes(path),
		);
		if (remainingFavorites.length !== favoritePaths().length) {
			await updateFavorites(remainingFavorites);
		}
		const remainingPins = pinnedPaths().filter(
			(path) => !removedPaths.includes(path),
		);
		if (remainingPins.length !== pinnedPaths().length) {
			await updatePinned(remainingPins);
		}
	};

	const renamePinned = async (from: string, to: string) => {
		if (!pinnedPaths().includes(from)) return;
		await updatePinned(
			pinnedPaths().map((path) => (path === from ? to : path)),
		);
	};

	const renameFavorite = async (from: string, to: string) => {
		if (!favoritePaths().includes(from)) return;
		await updateFavorites(
			favoritePaths().map((path) => (path === from ? to : path)),
		);
	};

	/** Follows bookmarks whose targets moved into `destinationDir`. */
	const followMove = async (movedSources: string[], destinationDir: string) => {
		if (favoritePaths().some((favorite) => movedSources.includes(favorite))) {
			await updateFavorites(
				favoritePaths().map((favorite) =>
					movedSources.includes(favorite)
						? movedPath(favorite, destinationDir)
						: favorite,
				),
			);
		}
		if (pinnedPaths().some((pin) => movedSources.includes(pin))) {
			await updatePinned(
				pinnedPaths().map((pin) =>
					movedSources.includes(pin) ? movedPath(pin, destinationDir) : pin,
				),
			);
		}
	};

	return {
		favorites,
		favoritePaths,
		pinnedEntries,
		pinnedPaths,
		initFromConfig,
		loadPinned,
		isPinned,
		isFavorite,
		pinFolder,
		unpinFolder,
		toggleFavoriteBatch,
		clearFavoriteStatus,
		markFavoriteFailed,
		pruneRemoved,
		renamePinned,
		renameFavorite,
		followMove,
	};
}
