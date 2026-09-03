import { createSignal, For, onMount, Show } from "solid-js";
import { extractError, getDefaultDirectory, listDirectory } from "../commands";
import {
	DEFAULT_EXPLORER_SORT,
	sortEntries,
	validExplorerSort,
} from "../lib/explorer";
import { useConfig } from "../stores/configStore";
import type { ExplorerSortBy, FsEntry } from "../types";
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

interface DatabasePickerDialogProps {
	initialPath: string | null;
	fallbackPath?: string | null;
	onSelect: (path: string) => void;
	onClose: () => void;
}

export function DatabasePickerDialog(props: DatabasePickerDialogProps) {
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

	// Initialize sort from persisted explorer sort (shared with main explorer)
	const cfg = configStore.config()?.explorerSort;
	if (cfg && validExplorerSort(cfg)) setSortConfig(cfg);

	const loadDirectory = async (path: string) => {
		path = normalizeExplorerPath(path);
		setSelectedIndex(null);
		setError(null);
		setLoading(true);
		try {
			const result = await listDirectory(path);
			// Only directories and cbdb databases; hide pgn_file per spec.
			const filtered = result.filter((e) => e.entry_type !== "pgn_file");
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
		// Ephemeral: do not touch lastOpenedDir / localStorage.
		let start: string | null = null;
		if (props.initialPath) {
			start = parentPath(props.initialPath);
		}
		if (start) {
			const normalized = normalizeExplorerPath(start);
			if (await loadDirectory(normalized)) {
				setCurrentPath(normalized);
				// Pre-select the current reference db if it lives here.
				const idx = entries().findIndex((e) => e.path === props.initialPath);
				if (idx >= 0) setSelectedIndex(idx);
				return;
			}
		}
		// Fall back to the main window explorer cwd when reference is cleared.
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

	const canSelect = () => selectedEntry()?.entry_type === "database";

	const handleActivate = async (entry: FsEntry) => {
		if (entry.entry_type === "directory") {
			await navigateTo(entry.path);
		} else if (entry.entry_type === "database") {
			props.onSelect(entry.path);
		}
	};

	const handleConfirm = () => {
		const entry = selectedEntry();
		if (entry?.entry_type === "database") {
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
			ariaLabel="Select reference database"
			class="database-picker"
		>
			<DialogHeader title="Select reference database" close={props.onClose} />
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
								<div class="database-picker__empty">
									No databases in this folder
								</div>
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
				<Show when={selectedEntry()?.entry_type === "database"}>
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
