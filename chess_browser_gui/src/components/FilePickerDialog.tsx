import { createSignal, For, onMount, Show } from "solid-js";
import { extractError, getDefaultDirectory, listDirectory } from "../commands";
import {
	DEFAULT_EXPLORER_SORT,
	sortEntries,
	validExplorerSort,
} from "../lib/explorer";
import { useConfig } from "../stores/configStore";
import type { ExplorerSortBy, FsEntry, FsEntryType } from "../types";
import { loadLastOpenedDir, normalizeExplorerPath, parentPath } from "../utils";
import { AddressBar } from "./AddressBar";
import { EntryList } from "./EntryList";
import { ExplorerHeader } from "./FileExplorer/ExplorerHeader";
import { ArrowDownIcon, ArrowUpIcon, RefreshIcon, SortIcon } from "./icons";
import { Button } from "./ui/Button";
import { ContextMenu } from "./ui/ContextMenu";
import { DialogFooter } from "./ui/DialogFooter";
import { DialogHeader } from "./ui/DialogHeader";
import { Modal } from "./ui/Modal";
import { StatusMessage } from "./ui/StatusMessage";
import "./DatabasePickerDialog.css";

const FALLBACK_PATH = "/";

export type FilePickerMode = "database" | "executable";

interface FilePickerDialogProps {
	title?: string;
	initialPath: string | null;
	fallbackPath?: string | null;
	mode?: FilePickerMode;
	/** Override filter — if not provided, derived from mode */
	filter?: (entry: FsEntry) => boolean;
	selectableTypes?: FsEntryType[];
	emptyMessage?: string;
	onSelect: (path: string) => void;
	onClose: () => void;
}

function defaultFilter(mode: FilePickerMode): (e: FsEntry) => boolean {
	if (mode === "executable") {
		return (e) => e.entry_type === "directory" || e.entry_type === "executable";
	}
	// database mode: directories + databases (hide pgn, executable, generic files)
	return (e) => e.entry_type === "directory" || e.entry_type === "database";
}

function defaultSelectable(mode: FilePickerMode): FsEntryType[] {
	return mode === "executable" ? ["executable"] : ["database"];
}

export function FilePickerDialog(rawProps: FilePickerDialogProps) {
	const props = {
		title:
			rawProps.title ??
			(rawProps.mode === "executable"
				? "Select engine executable"
				: "Select reference database"),
		mode: rawProps.mode ?? "database",
		filter: rawProps.filter,
		selectableTypes: rawProps.selectableTypes,
		emptyMessage:
			rawProps.emptyMessage ??
			(rawProps.mode === "executable"
				? "No executables here"
				: "No databases in this folder"),
		initialPath: rawProps.initialPath,
		fallbackPath: rawProps.fallbackPath,
		onSelect: rawProps.onSelect,
		onClose: rawProps.onClose,
	};

	const filterFn = props.filter ?? defaultFilter(props.mode);
	const selectable = new Set<FsEntryType>(
		props.selectableTypes ?? defaultSelectable(props.mode),
	);

	const configStore = useConfig();
	const [currentPath, setCurrentPath] = createSignal(FALLBACK_PATH);
	const [entries, setEntries] = createSignal<FsEntry[]>([]);
	const [selectedIndex, setSelectedIndex] = createSignal<number | null>(null);
	const [error, setError] = createSignal<string | null>(null);
	const [inputResetToken, setInputResetToken] = createSignal(0);
	const [loading, setLoading] = createSignal(true);
	const [pathHistory, setPathHistory] = createSignal<string[]>([]);
	const [sortConfig, setSortConfig] = createSignal(DEFAULT_EXPLORER_SORT);
	const [emptyContextMenu, setEmptyContextMenu] = createSignal<{
		x: number;
		y: number;
	} | null>(null);

	const cfg = configStore.config()?.explorerSort;
	if (cfg && validExplorerSort(cfg)) setSortConfig(cfg);

	const loadDirectory = async (path: string) => {
		path = normalizeExplorerPath(path);
		setSelectedIndex(null);
		setError(null);
		setLoading(true);
		try {
			const result = await listDirectory(path);
			const filtered = result.filter(filterFn);
			setEntries(sortEntries(filtered, sortConfig()));
			return true;
		} catch (e) {
			const err = extractError(e);
			setEntries([]);
			setError(err.message);
			setInputResetToken((t) => t + 1);
			return false;
		} finally {
			setLoading(false);
		}
	};

	const updateSort = (
		sortBy: ExplorerSortBy,
		direction = sortConfig().direction,
	) => {
		const next = { sortBy, direction };
		setSortConfig(next);
		setEntries((cur) => sortEntries(cur, next));
		setEmptyContextMenu(null);
		void configStore.save({ explorerSort: next }).catch(() => {});
	};

	const navigateTo = async (path: string, recordHistory = true) => {
		path = normalizeExplorerPath(path);
		const prev = currentPath();
		if (!(await loadDirectory(path))) return false;
		if (recordHistory && path !== prev) {
			setPathHistory((h) => [...h, prev].slice(-50));
		}
		setCurrentPath(path);
		return true;
	};

	onMount(async () => {
		let start: string | null = null;
		if (props.initialPath) {
			start = parentPath(props.initialPath);
		}
		if (start) {
			const normalized = normalizeExplorerPath(start);
			if (await loadDirectory(normalized)) {
				setCurrentPath(normalized);
				const idx = entries().findIndex((e) => e.path === props.initialPath);
				if (idx >= 0) setSelectedIndex(idx);
				return;
			}
		}
		const fallback = props.fallbackPath ?? loadLastOpenedDir() ?? null;
		if (fallback) {
			const normalized = normalizeExplorerPath(fallback);
			if (await loadDirectory(normalized)) {
				setCurrentPath(normalized);
				return;
			}
		}
		const configured = configStore.config()?.defaultDirectory;
		if (configured) {
			const normalized = normalizeExplorerPath(configured);
			if (await loadDirectory(normalized)) {
				setCurrentPath(normalized);
				return;
			}
		}
		try {
			const home = await getDefaultDirectory();
			const normalized = normalizeExplorerPath(home);
			if (await loadDirectory(normalized)) {
				setCurrentPath(normalized);
				return;
			}
		} catch {
			// fall through
		}
		await loadDirectory(FALLBACK_PATH);
		setCurrentPath(FALLBACK_PATH);
	});

	const handleSelect = (index: number) => {
		setSelectedIndex(index);
	};

	const selectedEntry = () => {
		const idx = selectedIndex();
		if (idx == null) return null;
		return entries()[idx] ?? null;
	};

	const canSelect = () => {
		const e = selectedEntry();
		return e != null && selectable.has(e.entry_type);
	};

	const handleActivate = async (entry: FsEntry) => {
		if (entry.entry_type === "directory") {
			await navigateTo(entry.path);
		} else if (selectable.has(entry.entry_type)) {
			props.onSelect(entry.path);
		}
	};

	const handleConfirm = () => {
		const entry = selectedEntry();
		if (entry && selectable.has(entry.entry_type)) {
			props.onSelect(entry.path);
		}
	};

	const isRoot = () => parentPath(currentPath()) === currentPath();

	const handleEmptyContextMenu = (e: MouseEvent) => {
		e.preventDefault();
		setEmptyContextMenu({ x: e.clientX, y: e.clientY });
	};

	return (
		<Modal
			onClose={props.onClose}
			ariaLabel={props.title}
			class="database-picker"
		>
			<DialogHeader title={props.title} close={props.onClose} />
			<div class="database-picker__body">
				<AddressBar
					path={currentPath()}
					error={error()}
					revertToken={inputResetToken()}
					onNavigate={(p) => void navigateTo(p)}
					onBack={async () => {
						const h = pathHistory();
						const prev = h[h.length - 1];
						if (!prev) return;
						if (await navigateTo(prev, false)) setPathHistory(h.slice(0, -1));
					}}
					backDisabled={pathHistory().length === 0}
					onUp={() => void navigateTo(parentPath(currentPath()))}
					upDisabled={isRoot()}
					onRefresh={() => void loadDirectory(currentPath())}
				/>
				<Show when={error()}>
					<StatusMessage variant="danger" class="database-picker__error">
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
						updateSort(key, nextDir);
					}}
				/>
				<div class="database-picker__list-wrap">
					<Show
						when={!loading()}
						fallback={
							<div class="database-picker__loading">
								<span class="spinner spinner--mini" /> Loading…
							</div>
						}
					>
						<Show
							when={entries().length > 0}
							fallback={
								<div class="database-picker__empty">{props.emptyMessage}</div>
							}
						>
							<EntryList
								entries={entries()}
								selectedIndex={selectedIndex()}
								onSelect={handleSelect}
								onActivate={handleActivate}
								onClearSelection={() => setSelectedIndex(null)}
								onEmptyContextMenu={handleEmptyContextMenu}
							/>
						</Show>
					</Show>
				</div>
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
								onClick={() => void loadDirectory(currentPath())}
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
										["size", "Size"],
										["mtime", "Date modified"],
									] as [ExplorerSortBy, string][]
								}
							>
								{([sortBy, label]) => (
									<button
										type="button"
										class="context-menu__item"
										onClick={() => updateSort(sortBy)}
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
								onClick={() => updateSort(sortConfig().sortBy, "asc")}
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
								onClick={() => updateSort(sortConfig().sortBy, "desc")}
							>
								<span class="context-menu__item-icon">
									<ArrowDownIcon size={14} />
								</span>
								<span class="context-menu__item-label">
									{sortConfig().direction === "desc" ? "[x] " : "    "}
									Descending
								</span>
							</button>
						</ContextMenu>
					)}
				</Show>
				<Show
					when={selectedEntry() && selectable.has(selectedEntry()!.entry_type)}
				>
					<div
						class="database-picker__selection"
						title={selectedEntry()?.path ?? ""}
					>
						Selected: {selectedEntry()?.path}
					</div>
				</Show>
			</div>
			<DialogFooter>
				<Button variant="cancel" onClick={props.onClose}>
					Cancel
				</Button>
				<Button
					variant="primary"
					disabled={!canSelect()}
					onClick={handleConfirm}
				>
					Select
				</Button>
			</DialogFooter>
		</Modal>
	);
}
