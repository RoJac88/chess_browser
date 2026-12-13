import { createEffect, createSignal, Show } from "solid-js";
import { useAction, useDispatch } from "../actions";
import { events } from "../bindings";
import type {
	FavoriteEntry,
	FsEntry,
	OpenDatabase,
	PinnedFolderEntry,
} from "../commands";
import { useTauriEvent } from "../lib/composables";
import { sortEntries } from "../lib/explorer";
import { showError, showSuccess } from "../notify";
import { useConfig } from "../stores/configStore";
import { useTasks } from "../stores/tasksStore";
import { toolbarIconSize } from "../uiPreferences";
import { hashString } from "../utils";
import { openOrFocusWindow } from "../webview";
import { AddressBar } from "./AddressBar";
import { EntryList } from "./EntryList";
import { FavoritesList } from "./FavoritesList";
import { ExplorerClipboardButton } from "./FileExplorer/ExplorerClipboardButton";
import { ExplorerEmptyContextMenu } from "./FileExplorer/ExplorerEmptyContextMenu";
import { ExplorerEntryContextMenu } from "./FileExplorer/ExplorerEntryContextMenu";
import { ExplorerHeader } from "./FileExplorer/ExplorerHeader";
import { FileExplorerDialogs } from "./FileExplorer/FileExplorerDialogs";
import { isGameEntry } from "./FileExplorer/gameEntry";
import { useExplorerBookmarks } from "./FileExplorer/useExplorerBookmarks";
import { useExplorerDragDrop } from "./FileExplorer/useExplorerDragDrop";
import { useExplorerFileOps } from "./FileExplorer/useExplorerFileOps";
import { useExplorerListing } from "./FileExplorer/useExplorerListing";
import { useExplorerSelection } from "./FileExplorer/useExplorerSelection";
import {
	DatabaseIcon,
	DeleteIcon,
	DirectoryIcon,
	EditIcon,
	GearIcon,
	PgnFileIcon,
} from "./icons";
import { Divider } from "./ui/Divider";
import { IconButton } from "./ui/IconButton";
import { StatusMessage } from "./ui/StatusMessage";
import { Toolbar } from "./ui/Toolbar";
import "./FileExplorer.css";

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
	const [contextMenu, setContextMenu] = createSignal<{
		x: number;
		y: number;
		entry: FsEntry;
	} | null>(null);
	const [emptyContextMenu, setEmptyContextMenu] = createSignal<{
		x: number;
		y: number;
	} | null>(null);
	const [propertiesEntry, setPropertiesEntry] = createSignal<FsEntry | null>(
		null,
	);
	const [settingsOpen, setSettingsOpen] = createSignal(false);
	const [selectedFavoritePath, setSelectedFavoritePath] = createSignal<
		string | null
	>(null);

	const closeContextMenu = () => setContextMenu(null);
	const closeEmptyContextMenu = () => setEmptyContextMenu(null);

	const bookmarks = useExplorerBookmarks({
		configStore,
		removeFromListing: (path) =>
			listing.removeEntries((entry) => entry.path === path),
		reloadListing: () => listing.reload(),
		clearSelectedIndex: () => selection.setSelectedIndex(null),
	});
	const listing = useExplorerListing({
		configStore,
		pinnedPaths: bookmarks.pinnedPaths,
		favoritePaths: bookmarks.favoritePaths,
		resetSelection: () => {
			selection.setSelectedIndex(null);
			selection.setLastExtendedIndex(null);
			setSelectedFavoritePath(null);
		},
		closeEmptyContextMenu,
	});
	const { entries, currentPath, sortConfig } = listing;
	const selection = useExplorerSelection({
		entries,
		favorites: bookmarks.favorites,
		selectedFavoritePath,
		setSelectedFavoritePath,
	});
	const {
		selectedIndex,
		setSelectedIndex,
		selectedIndices,
		clearExplorerSelection,
		explorerOwnsFocus,
	} = selection;

	let configInitialized = false;
	createEffect(() => {
		const config = configStore.config();
		if (!config || configInitialized) return;
		configInitialized = true;
		listing.applyConfigSort(config.explorerSort);
		bookmarks.initFromConfig(config, (pinned) =>
			listing.removeEntries((entry) => pinned.has(entry.path)),
		);
	});

	/** Game files among the multi-selection, else the single selection. */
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

	const fileOps = useExplorerFileOps({
		listing,
		bookmarks,
		isDbBusy,
		currentSelection,
		selectIndex: setSelectedIndex,
		closeMenus: () => {
			closeContextMenu();
			closeEmptyContextMenu();
		},
	});
	const dragDrop = useExplorerDragDrop({
		entries,
		selectedIndices,
		performMove: fileOps.performMove,
	});

	useTauriEvent(events.databaseOpenFailed, (payload) => {
		const { path, code, message } = payload;
		const status: FavoriteEntry["status"] =
			code === "database_not_found"
				? "missing"
				: code === "database_access_denied"
					? "access_denied"
					: "invalid";

		if (code === "database_not_found") {
			listing.removeEntries((entry) => entry.path === path);
			if (
				selectedFavoritePath() === path &&
				!bookmarks.favoritePaths().includes(path)
			) {
				setSelectedFavoritePath(null);
				setSelectedIndex(null);
			} else if (selectedFavoritePath() === path) {
				setSelectedIndex(null);
			}
		}
		bookmarks.markFavoriteFailed(path, status, message);
	});

	const handleActivate = async (
		entry: FsEntry,
		source?: "favorite" | "explorer",
	) => {
		if (entry.entry_type === "database") {
			bookmarks.clearFavoriteStatus(entry.path);
		}
		if (isGameEntry(entry)) {
			if (source === "favorite") {
				setSelectedFavoritePath(entry.path);
				clearExplorerSelection();
			} else {
				setSelectedFavoritePath(null);
				const idx = listing.indexOfPath(entry.path);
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
			await listing.navigateTo(entry.path);
		}
	};

	/** Pinned folders share the active sort rule with the main listing. */
	const sortedPinned = () =>
		sortEntries(bookmarks.pinnedEntries(), sortConfig());

	const handlePinnedActivate = async (entry: PinnedFolderEntry) => {
		if (entry.status !== "available") return;
		await listing.navigateTo(entry.path);
	};

	const handleOpenInWindow = (entry: FsEntry) => {
		if (!isGameEntry(entry)) return;
		bookmarks.clearFavoriteStatus(entry.path);
		setSelectedFavoritePath(entry.path);
		const idx = listing.indexOfPath(entry.path);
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

	const handleRefresh = async () => {
		const anchorIndex = selectedIndex();
		const anchor = anchorIndex != null ? entries()[anchorIndex]?.path : null;
		await bookmarks.loadPinned();
		if (!(await listing.reload())) return;
		if (anchor != null) {
			const idx = listing.indexOfPath(anchor);
			if (idx >= 0) setSelectedIndex(idx);
		}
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

	let favoritesRef: HTMLDivElement | undefined;

	const deleteEnabled = () => currentSelection().length > 0;
	// ChessBase databases span many companion files; renaming them safely is
	// not supported, so the toolbar button stays disabled for them.
	const canRenameSelection = () =>
		currentSelection().length === 1 &&
		currentSelection()[0].entry_type !== "chessbase";

	/** Entries the context menu's batch items act on: the database/PGN part
	 * of the multi-selection plus the clicked entry, or just that entry. */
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

	/** True when the context menu targets a pinned folder that is currently
	 * missing or inaccessible: Unpin stays available, but Rename/Delete
	 * would only produce backend errors. */
	const isMenuPinUnavailable = () => {
		const entry = contextMenu()?.entry;
		if (!entry) return false;
		return bookmarks
			.pinnedEntries()
			.some((pin) => pin.path === entry.path && pin.status !== "available");
	};

	const handleContextMenu = (entry: FsEntry, e: MouseEvent) => {
		e.preventDefault();
		setContextMenu({ x: e.clientX, y: e.clientY, entry });
	};

	const handleEmptyContextMenu = (e: MouseEvent) => {
		e.preventDefault();
		setContextMenu(null);
		setEmptyContextMenu({ x: e.clientX, y: e.clientY });
	};

	/** The entry an action targets: its context, else the context menu's. */
	const actionEntry = (ctx: unknown) =>
		(ctx as FsEntry | undefined) ?? contextMenu()?.entry;

	useAction({
		id: "explorer.navigate-back",
		when: (event) => {
			const target = event.target as HTMLElement | null;
			return (
				listing.pathHistory().length > 0 &&
				target?.closest("input, textarea, [contenteditable='true']") == null
			);
		},
		run: listing.goBack,
	});
	useAction({
		id: "explorer.go-up",
		when: () => !listing.isRoot(),
		run: listing.goUp,
	});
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
			setSelectedFavoritePath(bookmarks.favorites()[0]?.path ?? null);
			favoritesRef?.focus();
		},
	});
	useAction({
		id: "explorer.focus-items",
		run: selection.selectTopVisibleEntry,
	});
	useAction({
		id: "explorer.activate",
		when: (e) =>
			selection.favoritesOwnsFocus(e) && selectedFavoritePath() !== null,
		run: () => {
			const entry = bookmarks
				.favorites()
				.find((item) => item.path === selectedFavoritePath());
			if (entry) void handleActivate(entry, "favorite");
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
			if (entry) void handleActivate(entry, "explorer");
		},
	});
	useAction({
		id: "explorer.new-database",
		run: () => {
			closeEmptyContextMenu();
			fileOps.setNewDbOpen(true);
		},
	});
	useAction({
		id: "explorer.new-pgn-database",
		run: () => {
			closeEmptyContextMenu();
			fileOps.setNewPgnOpen(true);
		},
	});
	useAction({
		id: "explorer.new-folder",
		run: () => {
			closeEmptyContextMenu();
			fileOps.setNewFolderOpen(true);
		},
	});
	useAction({
		id: "explorer.open-new-window",
		run: (ctx) => {
			const entry = actionEntry(ctx);
			if (!entry) return;
			closeContextMenu();
			handleOpenInWindow(entry);
		},
	});
	useAction({
		id: "explorer.purge-deleted",
		run: (ctx) => {
			const entry = actionEntry(ctx);
			if (!entry) return;
			closeContextMenu();
			fileOps.setPurgeTarget(entry);
		},
	});
	useAction({
		id: "explorer.toggle-favorite",
		run: (ctx) => {
			const batch = (ctx as FsEntry[] | undefined) ?? getContextMenuEntries();
			closeContextMenu();
			void bookmarks.toggleFavoriteBatch(batch);
		},
	});
	useAction({
		id: "explorer.pin-folder",
		run: (ctx) => {
			const entry = actionEntry(ctx);
			if (!entry) return;
			closeContextMenu();
			void bookmarks.pinFolder(entry);
		},
	});
	useAction({
		id: "explorer.unpin-folder",
		run: (ctx) => {
			const entry = actionEntry(ctx);
			if (!entry) return;
			closeContextMenu();
			void bookmarks.unpinFolder(entry.path);
		},
	});
	useAction({
		id: "explorer.open-properties",
		run: (ctx) => {
			const entry = actionEntry(ctx);
			if (!entry) return;
			closeContextMenu();
			setPropertiesEntry(entry);
		},
	});
	useAction({
		id: "explorer.sort-by-name",
		run: () => listing.updateSort("name"),
	});
	useAction({
		id: "explorer.sort-by-type",
		run: () => listing.updateSort("type"),
	});
	useAction({
		id: "explorer.sort-by-size",
		run: () => listing.updateSort("size"),
	});
	useAction({
		id: "explorer.sort-by-mtime",
		run: () => listing.updateSort("mtime"),
	});
	useAction({
		id: "explorer.sort-ascending",
		run: () => listing.updateSort(sortConfig().sortBy, "asc"),
	});
	useAction({
		id: "explorer.sort-descending",
		run: () => listing.updateSort(sortConfig().sortBy, "desc"),
	});
	useAction({
		id: "explorer.refresh",
		run: () => void handleRefresh(),
	});
	useAction({
		id: "explorer.delete",
		when: (e) => explorerOwnsFocus(e) && currentSelection().length > 0,
		run: (ctx) => void fileOps.handleDelete(ctx as FsEntry[] | undefined),
	});
	useAction({
		id: "explorer.rename",
		when: (e) => explorerOwnsFocus(e) && canRenameSelection(),
		run: (ctx) => {
			const batch = (ctx as FsEntry[] | undefined) ?? currentSelection();
			if (batch.length !== 1) return;
			closeContextMenu();
			fileOps.setRenameTarget(batch[0]);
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
			<ExplorerClipboardButton
				active={props.activeClipboard}
				onOpen={props.onClipboardOpen}
			/>
			<Divider />
			<FavoritesList
				favorites={bookmarks.favorites()}
				selectedPath={selectedFavoritePath()}
				activePath={props.activeDbPath}
				dragOverPath={dragDrop.dragOverPath()}
				onActivate={(entry) => handleActivate(entry, "favorite")}
				onOpenInWindow={handleOpenInWindow}
				onContextMenu={handleContextMenu}
				onDragOver={dragDrop.handleDragEnter}
				onDragEnter={dragDrop.handleDragEnter}
				onDragLeave={dragDrop.handleDragLeave}
				onDrop={dragDrop.handleDrop}
				onDragStart={dragDrop.handleDragStart}
				onDragEnd={dragDrop.handleDragEnd}
				draggingPath={dragDrop.draggingPath()}
				onContainerRef={(element) => {
					favoritesRef = element;
				}}
			/>
			<Divider />
			<AddressBar
				path={currentPath()}
				error={listing.error()}
				revertToken={listing.inputResetToken()}
				onNavigate={(path) => listing.navigateTo(path)}
				onBack={() => dispatch("explorer.navigate-back")}
				backDisabled={listing.pathHistory().length === 0}
				onUp={() => dispatch("explorer.go-up")}
				upDisabled={listing.isRoot()}
				onRefresh={() => dispatch("explorer.refresh")}
			/>
			<Divider />
			<Show when={listing.error()}>
				<StatusMessage variant="danger" class="file-explorer__error">
					{listing.error()}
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
					listing.updateSort(key, nextDir);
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
				onSelect={selection.handleSelect}
				onActivate={(entry) => handleActivate(entry, "explorer")}
				onOpenInWindow={(entry) => dispatch("explorer.open-new-window", entry)}
				onClearSelection={clearExplorerSelection}
				onContextMenu={handleContextMenu}
				onEmptyContextMenu={handleEmptyContextMenu}
				onMultiSelect={selection.handleMultiSelect}
				onRangeSelect={selection.handleRangeSelect}
				multiSelected={selection.isMultiSelected}
				onDragStart={dragDrop.handleDragStart}
				onDragEnd={dragDrop.handleDragEnd}
				onDragOver={dragDrop.handleDragEnter}
				onDragEnter={dragDrop.handleDragEnter}
				onDragLeave={dragDrop.handleDragLeave}
				onDrop={dragDrop.handleDrop}
				dragOverPath={dragDrop.dragOverPath()}
				draggingPath={dragDrop.draggingPath()}
				onContainerRef={selection.setEntryListRef}
			/>
			<Show when={emptyContextMenu()}>
				{(menu) => (
					<ExplorerEmptyContextMenu
						x={menu().x}
						y={menu().y}
						sortConfig={sortConfig()}
						dispatch={dispatch}
						onClose={closeEmptyContextMenu}
					/>
				)}
			</Show>
			<Show when={contextMenu()}>
				{(menu) => (
					<ExplorerEntryContextMenu
						x={menu().x}
						y={menu().y}
						entry={menu().entry}
						targets={getContextMenuEntries()}
						isFavorite={bookmarks.isFavorite}
						isPinned={bookmarks.isPinned}
						pinUnavailable={isMenuPinUnavailable()}
						referenceDatabase={configStore.config()?.referenceDatabase}
						onSetReferenceDatabase={(path) => void setReferenceDatabase(path)}
						dispatch={dispatch}
						onClose={closeContextMenu}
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
						disabled={!canRenameSelection()}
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
				purgeTarget={fileOps.purgeTarget()}
				onPurgeConfirm={fileOps.handlePurgeConfirm}
				onPurgeCancel={() => fileOps.setPurgeTarget(null)}
				newDbOpen={fileOps.newDbOpen()}
				newPgnOpen={fileOps.newPgnOpen()}
				newFolderOpen={fileOps.newFolderOpen()}
				currentPath={currentPath()}
				onCreateDatabase={fileOps.handleCreateDatabase}
				onCreatePgnDatabase={fileOps.handleCreatePgnDatabase}
				onCreateFolder={fileOps.handleCreateFolder}
				onNewDbClose={() => fileOps.setNewDbOpen(false)}
				onNewPgnClose={() => fileOps.setNewPgnOpen(false)}
				onNewFolderClose={() => fileOps.setNewFolderOpen(false)}
				renameTarget={fileOps.renameTarget()}
				onRenameSubmit={fileOps.handleRenameSubmit}
				onRenameCancel={() => fileOps.setRenameTarget(null)}
				deleteConfirm={fileOps.deleteConfirm()}
				deleting={fileOps.deleting()}
				onConfirmPermanentDelete={fileOps.confirmPermanentDelete}
				onDeleteCancel={fileOps.closeDeleteConfirm}
				settingsOpen={settingsOpen()}
				onSettingsClose={() => setSettingsOpen(false)}
			/>
		</div>
	);
}
