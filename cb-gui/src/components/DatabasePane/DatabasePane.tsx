import { emit } from "@tauri-apps/api/event";
import {
	batch,
	createEffect,
	createMemo,
	createSignal,
	onCleanup,
	Show,
} from "solid-js";
import { useAction, useDispatch } from "../../actions";
import type {
	CommandError,
	ImportProgressDto,
	IngestReport,
} from "../../commands";
import {
	appendGamesToScratchpad,
	cancelImport,
	cancelIndexRebuild,
	copyGamesPgn,
	deleteGames,
	extractError,
	type GameSelector,
	type GameTransferReport,
	importGameTransfer,
	inspectGameTransfer,
	listEvents,
	listPlayers,
	openDatabase,
	pasteFromClipboard,
	pgnDeleteGames,
	pgnListGames,
	queryGames,
	readClipboardText,
	restoreGames,
	type SelectionStats,
	selectionStats,
} from "../../commands";
import {
	DATABASES_CHANGED_EVENT,
	type DatabasesChangedPayload,
} from "../../fsEvents";
import {
	type GameTransferDestination,
	type GameTransferPayload,
	readGameTransfer,
} from "../../gameTransfer";
import {
	useColumnDefaults,
	useColumnWidths,
	usePersistedSort,
	useSelectionState,
	useTauriEvent,
} from "../../lib/composables";
import { acceptImportProgress } from "../../lib/importProgress";
import { showError, showSuccess } from "../../notify";
import type {
	EntityEntry,
	GameFilter,
	GameRecord,
	OpenDatabase,
	PgnParseError,
} from "../../types";
import { DEFAULT_COLUMNS } from "../../types";
import {
	applyColumnDefaults,
	hashString,
	loadActiveTab,
	loadColumnOrder,
	pluralize,
	saveActiveTab,
	saveColumnOrder,
	sortGames,
} from "../../utils";
import { openGameWindow } from "../../webview";
import { getWindowKind } from "../../windowKind";
import { GameTransferDialog } from "../GameTransferDialog";
import { ClipboardPlusIcon, InfoIcon, NewGameIcon, PasteIcon } from "../icons";
import { PropertiesDialog } from "../PropertiesDialog";
import { ConfirmDialog } from "../ui/ConfirmDialog";
import { ContextMenu } from "../ui/ContextMenu";
import { LoadingState } from "../ui/LoadingState";
import { StatusBar } from "../ui/StatusBar";
import { StatusMessage } from "../ui/StatusMessage";
import type { ClipboardSource } from "./ClipboardSourceDialog";
import { ClipboardSourceDialog } from "./ClipboardSourceDialog";
import type { DatabaseTab } from "./DatabaseTabs";
import { DatabaseTabs } from "./DatabaseTabs";
import { ROW_HEIGHT } from "./DataTable";
import { EntityList } from "./EntityList";
import { FilterDialog } from "./FilterDialog";
import { GamesTable } from "./GamesTable";
import { GamesToolbar } from "./GamesToolbar";
import "./DatabasePane.css";

interface DatabasePaneProps {
	database: OpenDatabase;
	onClose: () => void;
}

function hasFilter(f: GameFilter): boolean {
	return Object.entries(f).some(([k, v]) => {
		if (k === "ignoreColors") return v === true;
		if (Array.isArray(v)) return v.length > 0;
		return v != null && v !== "" && !(typeof v === "number" && isNaN(v));
	});
}

function openErrorTitle(code: string): string {
	if (code === "incompatible_version") return "Incompatible database";
	if (code === "database_not_found") return "Database deleted";
	if (code === "database_moved") return "Database moved";
	return "Could not open database";
}

export function DatabasePane(props: DatabasePaneProps) {
	let gamesTableAreaRef: HTMLDivElement | undefined;
	const [allGames, setAllGames] = createSignal<GameRecord[]>([]);
	const [totalCount, setTotalCount] = createSignal(0);
	const pageCache = new Map<number, GameRecord[]>();
	const [cacheVersion, setCacheVersion] = createSignal(0);
	const PAGE_SIZE = 500;
	const MAX_CACHED_PAGES = 20;
	/**
	 * All-matching selection: captures the filter at the moment select-all was
	 * pressed. `selection` then holds *exclusions* until the mode is left.
	 */
	const [allMatching, setAllMatching] = createSignal<{
		filterSnapshot: GameFilter;
		snapshotTotal: number;
	} | null>(null);
	const [stats, setStats] = createSignal<SelectionStats | null>(null);
	const [filterLoading, setFilterLoading] = createSignal(false);
	const [rebuildProgress, setRebuildProgress] = createSignal<{
		done: number;
		total: number;
	} | null>(null);
	const [activeFilter, setActiveFilter] = createSignal<GameFilter>({});
	const [loadError, setLoadError] = createSignal<CommandError | null>(null);
	const [loading, setLoading] = createSignal(true);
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
	const [filterOpen, setFilterOpen] = createSignal(false);
	const savedTab = loadActiveTab();
	const [activeTab, setActiveTab] = createSignal<DatabaseTab>(
		savedTab === "games" || savedTab === "players" || savedTab === "events"
			? savedTab
			: "games",
	);
	const [players, setPlayers] = createSignal<EntityEntry[]>([]);
	const [events, setEvents] = createSignal<EntityEntry[]>([]);
	const [playersLoading, setPlayersLoading] = createSignal(false);
	const [eventsLoading, setEventsLoading] = createSignal(false);
	const [pgnErrors, setPgnErrors] = createSignal<PgnParseError[]>([]);
	const [deleteTarget, setDeleteTarget] = createSignal<number[] | null>(null);
	const [deleting, setDeleting] = createSignal(false);
	const [clipboardConflict, setClipboardConflict] = createSignal<{
		systemCount: number;
		appCount: number;
	} | null>(null);
	const [gameTransfer, setGameTransfer] = createSignal<{
		transfer: GameTransferPayload;
		destination: GameTransferDestination;
		state: "calculating" | "confirm" | "importing" | "cancelling" | "result";
		progress?: ImportProgressDto | null;
		reports?: GameTransferReport[] | null;
		error?: string | null;
	} | null>(null);
	const [emptyContextMenu, setEmptyContextMenu] = createSignal<{
		x: number;
		y: number;
	} | null>(null);
	const [propertiesOpen, setPropertiesOpen] = createSignal(false);

	useTauriEvent<{ path: string; gamesDone: number; gamesTotal: number }>(
		"index-rebuild-progress",
		(progress) => {
			if (progress.path === props.database.path) {
				setRebuildProgress({
					done: progress.gamesDone,
					total: progress.gamesTotal,
				});
			}
		},
	);
	useTauriEvent<{ path: string }>("index-rebuild-finished", (progress) => {
		if (progress.path === props.database.path) setRebuildProgress(null);
	});

	const reportOpenError = (error: unknown) => {
		const commandError = extractError(error);
		setLoadError(commandError);
		void emit("database-open-failed", {
			path: props.database.path,
			code: commandError.code,
			message: commandError.message,
		}).catch(() => {});
	};

	// A database deleted, renamed, or moved elsewhere (e.g. through another
	// window's explorer) breaks every further query against the old path.
	// Standalone database windows surface this through the error banner; in
	// the main window App owns the lifecycle and closes/follows instead.
	useTauriEvent<DatabasesChangedPayload>(DATABASES_CHANGED_EVENT, (payload) => {
		if (getWindowKind() === "main") return;
		if (payload.deletedPaths.includes(props.database.path)) {
			setLoadError({
				code: "database_not_found",
				message: "This database was deleted.",
			});
			return;
		}
		if (
			payload.renamedPaths.some((entry) => entry.from === props.database.path)
		) {
			setLoadError({
				code: "database_moved",
				message: "This database was moved or renamed.",
			});
		}
	});

	const isPgn = () => props.database.kind === "pgn";

	const availableTabs = (): DatabaseTab[] =>
		isPgn() ? ["games"] : ["games", "players", "events"];

	let loadGeneration = 0;
	let queryGeneration = 0;

	createEffect(() => {
		const gen = ++loadGeneration;
		const path = props.database.path;

		setLoading(true);
		setLoadError(null);
		setAllGames([]);
		setTotalCount(0);
		setAllMatching(null);
		pageCache.clear();
		setCacheVersion((v) => v + 1);
		clearSelection();
		setActiveFilter({});
		setActiveTab("games");
		setPlayers([]);
		setEvents([]);
		setPgnErrors([]);
		setPlayersLoading(true);
		setEventsLoading(true);

		void (async () => {
			try {
				if (isPgn()) {
					setPlayersLoading(false);
					setEventsLoading(false);
				} else {
					await openDatabase(path);
				}
				if (gen !== loadGeneration) return;

				const result = isPgn() ? await pgnListGames(path) : undefined;
				if (gen !== loadGeneration) return;
				if (isPgn() && result && "errors" in result) {
					batch(() => {
						setAllGames(result.games);
						setTotalCount(result.games.length);
					});
					setPgnErrors(result.errors);
				}

				if (!isPgn()) {
					await Promise.all([
						listPlayers(path).then((entries) => {
							if (gen === loadGeneration) setPlayers(entries);
						}),
						listEvents(path).then((entries) => {
							if (gen === loadGeneration) setEvents(entries);
						}),
					]);
				}
			} catch (err) {
				if (gen === loadGeneration) reportOpenError(err);
			} finally {
				if (gen === loadGeneration) {
					setLoading(false);
					setPlayersLoading(false);
					setEventsLoading(false);
				}
			}
		})();
	});

	const refreshGames = async () => {
		const gen = loadGeneration;
		try {
			const result = isPgn()
				? await pgnListGames(props.database.path)
				: undefined;
			if (gen !== loadGeneration) return;
			if (isPgn() && result && "errors" in result) {
				batch(() => {
					setAllGames(result.games);
					setTotalCount(result.games.length);
					setPgnErrors(result.errors);
				});
			}
			if (!isPgn()) {
				pageCache.clear();
				setCacheVersion((v) => v + 1);
				pageLoader.markWanted(0);
				await pageLoader.fetchPage(0);
			}
			setLoadError(null);
		} catch (err) {
			if (gen === loadGeneration) reportOpenError(err);
		}
	};

	const refreshEntities = async () => {
		if (isPgn()) return;
		const gen = loadGeneration;
		const path = props.database.path;
		await Promise.all([
			listPlayers(path)
				.then((entries) => {
					if (gen === loadGeneration) setPlayers(entries);
				})
				.catch(() => {}),
			listEvents(path)
				.then((entries) => {
					if (gen === loadGeneration) setEvents(entries);
				})
				.catch(() => {}),
		]);
	};

	useTauriEvent<{ path?: string }>("games-changed", (payload) => {
		if (payload.path === props.database.path) {
			clearSelection();
			setDeleteTarget(null);
			refreshGames();
			refreshEntities();
		}
	});

	// Page loader: dedups concurrent requests, caps backend concurrency, and
	// keeps a scrollbar drag's stale completions from ever evicting the
	// visible viewport.
	//
	// Freshness is tracked with a demand epoch instead of wall-clock time:
	// every render that touches a row re-marks its page, so a page demanded
	// after its fetch was issued is (still) on screen. A response commits
	// only when its page was re-demanded meanwhile OR nothing was rendered
	// at all since the fetch started (idle initial load / keyboard nav).
	const MAX_PAGE_FETCHES = 4;
	const pageLoader = (() => {
		type Ticket = {
			gens: { load: number; query: number };
			promise: Promise<void>;
		};
		let demandEpoch = 0;
		const inflight = new Map<number, Ticket>();
		const lastWanted = new Map<number, number>();
		const failedUntil = new Map<number, number>();
		let active = 0;
		const MAX_QUEUED_PAGE_FETCHES = 32;
		type WaitingJob = {
			epoch: number;
			run: () => void;
			cancel: () => void;
		};
		const waiting: WaitingJob[] = [];

		const schedule = (page: number, job: () => Promise<void>): Promise<void> =>
			new Promise((resolve, reject) => {
				const run = () => {
					active++;
					Promise.resolve()
						.then(job)
						.then(resolve, reject)
						.finally(() => {
							active--;
							if (waiting.length > 0) {
								// Most recently demanded pages are the ones currently
								// visible after a fast scrollbar jump.
								let next = 0;
								for (let i = 1; i < waiting.length; i++) {
									if (waiting[i].epoch > waiting[next].epoch) next = i;
								}
								waiting.splice(next, 1)[0].run();
							}
						});
				};
				if (active < MAX_PAGE_FETCHES) {
					run();
					return;
				}
				const queued: WaitingJob = {
					epoch: lastWanted.get(page) ?? demandEpoch,
					run,
					cancel: () => resolve(),
				};
				waiting.push(queued);
				if (waiting.length > MAX_QUEUED_PAGE_FETCHES) {
					let oldest = 0;
					for (let i = 1; i < waiting.length; i++) {
						if (waiting[i].epoch < waiting[oldest].epoch) oldest = i;
					}
					waiting.splice(oldest, 1)[0].cancel();
				}
			});

		const markWanted = (page: number) => {
			lastWanted.set(page, ++demandEpoch);
		};

		const evictOldestDemanded = () => {
			while (pageCache.size > MAX_CACHED_PAGES) {
				let victim = -1;
				let victimEpoch = Infinity;
				for (const cachedPage of pageCache.keys()) {
					if (inflight.has(cachedPage)) continue;
					const epoch = lastWanted.get(cachedPage) ?? 0;
					if (epoch < victimEpoch) {
						victim = cachedPage;
						victimEpoch = epoch;
					}
				}
				if (victim < 0) break;
				pageCache.delete(victim);
				lastWanted.delete(victim);
			}
		};

		const fetchPage = (page: number): Promise<void> => {
			if (isPgn()) return Promise.resolve();
			const cached = pageCache.get(page);
			if (cached) {
				markWanted(page);
				return Promise.resolve();
			}
			if ((failedUntil.get(page) ?? 0) > Date.now()) return Promise.resolve();

			const gens = { load: loadGeneration, query: queryGeneration };
			const existing = inflight.get(page);
			if (
				existing &&
				existing.gens.load === gens.load &&
				existing.gens.query === gens.query
			) {
				return existing.promise;
			}

			const promise = schedule(page, () => {
				// A fast scroll can leave many jobs queued. Do not query pages
				// that are no longer demanded by the current viewport.
				if (
					!lastWanted.has(page) ||
					gens.load !== loadGeneration ||
					gens.query !== queryGeneration
				) {
					return Promise.resolve();
				}
				return queryGames(
					props.database.path,
					activeFilter(),
					page * PAGE_SIZE,
					PAGE_SIZE,
					sortState().column,
					sortState().direction === "desc",
					page === 0,
				)
					.then((result) => {
						if (
							gens.load !== loadGeneration ||
							gens.query !== queryGeneration
						) {
							return;
						}
						// Only page 0 asks the backend for the COUNT;
						// deeper pages return 0 there and must not clobber it.
						if (page === 0) {
							if (result.total === 0 && result.games.length > 0) {
								console.warn(
									"[cbdb] page 0 returned no total despite rows; check queryGames includeTotal wiring",
								);
							}
							setTotalCount(result.total);
						}
						if (!lastWanted.has(page)) return;
						pageCache.set(page, result.games);
						evictOldestDemanded();
						setCacheVersion((v) => v + 1);
					})
					.catch((err) => {
						failedUntil.set(page, Date.now() + 2000);
						// Page-0 failures always surface; a stale generation must
						// never silently swallow the initial load error.
						if (page === 0) {
							reportOpenError(err);
						}
					})
					.finally(() => {
						if (inflight.get(page)?.promise === promise) inflight.delete(page);
					});
			});
			inflight.set(page, { gens, promise });
			return promise;
		};

		return { markWanted, fetchPage };
	})();

	createEffect(() => {
		activeFilter();
		sortState();
		if (isPgn()) return;
		const queryGen = ++queryGeneration;
		setAllMatching(null);
		clearSelection();
		pageCache.clear();
		setCacheVersion((v) => v + 1);
		setFilterLoading(true);
		pageLoader.markWanted(0);
		void pageLoader
			.fetchPage(0)
			.finally(() => {
				if (queryGen === queryGeneration) setFilterLoading(false);
			})
			.catch(() => {});
	});

	const derived = createMemo(() => {
		cacheVersion();
		const games = allGames();
		const sorted = isPgn() ? sortGames(games, sortState()) : games;
		return {
			filtered: isPgn() ? games : [],
			sorted,
			displayIds: sorted.map((g) => g.id),
			filterActive: hasFilter(activeFilter()),
		};
	});

	const sortedFilteredIds = () => derived().displayIds;
	const filterActive = () => derived().filterActive;

	const selectedGames = createMemo(() => {
		const loaded = isPgn() ? allGames() : [...pageCache.values()].flat();
		return loaded.filter((g) => selection().has(g.id));
	});

	/** The selection as a backend selector, or null when nothing is selected. */
	const currentSelector = (): GameSelector | null => {
		if (isPgn()) {
			if (selection().size === 0) return null;
			return { kind: "ids", ids: [...selection()] };
		}
		const all = allMatching();
		if (all) {
			return {
				kind: "allMatching",
				filter: all.filterSnapshot,
				excludeIds: [...selection()],
			};
		}
		if (selection().size === 0) return null;
		return { kind: "ids", ids: [...selection()] };
	};

	const selectedCount = () => {
		const all = allMatching();
		if (all) return Math.max(all.snapshotTotal - selection().size, 0);
		return selection().size;
	};

	let statsGeneration = 0;
	createEffect(() => {
		const sel = currentSelector();
		if (!sel) {
			statsGeneration++;
			setStats(null);
			return;
		}
		const gen = ++statsGeneration;
		const timer = setTimeout(() => {
			selectionStats(props.database.path, sel)
				.then((s) => {
					if (gen === statsGeneration) setStats(s);
				})
				.catch(() => {});
		}, 120);
		onCleanup(() => clearTimeout(timer));
	});

	const restoreMode = () => {
		if (isPgn()) return false;
		const s = stats();
		return !!s && s.total > 0 && s.deletable === 0 && s.restorable > 0;
	};

	createEffect(() => {
		saveActiveTab(activeTab());
	});

	const handleActivate = (id: number) => {
		const game = (isPgn() ? allGames() : [...pageCache.values()].flat()).find(
			(g) => g.id === id,
		);
		if (game?.deleted) return;
		const dbPath = encodeURIComponent(props.database.path);
		const format = isPgn() ? "&format=pgn" : "";
		const url = `/index.html?db=${dbPath}&game=${id}${format}`;
		const title = `Game #${id}`;
		const label = isPgn()
			? `game-pgn-${hashString(props.database.path)}-${id}`
			: `game-${id}`;
		openGameWindow(label, url, title);
	};

	const handleOpenPlayer = (player: EntityEntry) => {
		setActiveTab("games");
		setActiveFilter({ player: player.name });
	};

	const handleOpenEvent = (event: EntityEntry) => {
		setActiveTab("games");
		setActiveFilter({ event: event.name });
	};

	const handleDelete = () => {
		if (isPgn()) {
			const selected = selectedGames();
			if (selected.length === 0) return;
			setDeleteTarget(selected.map((g) => g.id));
			return;
		}

		const sel = currentSelector();
		if (!sel) return;

		const doRestore = restoreMode();
		setDeleting(true);
		const promise = doRestore
			? restoreGames(props.database.path, sel)
			: deleteGames(props.database.path, sel);
		promise
			.then((count) => {
				const verb = doRestore ? "restored" : "deleted";
				showSuccess(
					doRestore ? "Restored" : "Deleted",
					`${count} ${pluralize(count, "game")} ${verb}.`,
				);
			})
			.catch((e) => showError("Operation failed", extractError(e).message))
			.finally(() => setDeleting(false));
	};

	const handleConfirmDelete = async () => {
		const ids = deleteTarget();
		if (!ids || ids.length === 0) return;
		setDeleting(true);
		try {
			const count = await pgnDeleteGames(props.database.path, ids);
			setDeleteTarget(null);
			clearSelection();
			await refreshGames();
			showSuccess(
				"Deleted",
				`${count} ${pluralize(count, "game")} deleted from the PGN file.`,
			);
		} catch (e) {
			showError("Delete failed", extractError(e).message);
			setDeleteTarget(null);
			await refreshGames();
		} finally {
			setDeleting(false);
		}
	};

	const handleCopy = async () => {
		const sel = currentSelector();
		if (!sel) return;
		try {
			const result = await copyGamesPgn(
				props.database.path,
				isPgn() ? "pgn" : "chess_browser",
				sel,
			);
			if (result.count === 0) {
				showError("Nothing to copy", "No copyable games are selected.");
				return;
			}
			if (result.destination === "system") {
				showSuccess(
					"Copied",
					`${result.count} ${pluralize(result.count, "game")} copied to the clipboard.`,
				);
			} else {
				showSuccess(
					"Copied to app clipboard",
					`${result.count} ${pluralize(result.count, "game")} copied to the app clipboard, because the system clipboard could not hold them.`,
				);
			}
		} catch (e) {
			showError("Copy failed", extractError(e).message);
		}
	};

	const handleAppendToScratch = async () => {
		const sel = currentSelector();
		if (!sel) return;
		try {
			const count = await appendGamesToScratchpad(
				props.database.path,
				isPgn() ? "pgn" : "chess_browser",
				sel,
			);
			if (count === 0) {
				showError("Nothing to append", "No appendable games are selected.");
				return;
			}
			showSuccess(
				"Appended to app scratch",
				`${count} ${pluralize(count, "game")} appended to the app scratch.`,
			);
		} catch (e) {
			showError("Append failed", extractError(e).message);
		}
	};

	const showIngestReport = (report: IngestReport) => {
		const parts: string[] = [];
		if (report.gamesAdded > 0) parts.push(`${report.gamesAdded} added`);
		if (report.gamesRestored > 0)
			parts.push(`${report.gamesRestored} restored`);
		if (report.gamesSkipped > 0) parts.push(`${report.gamesSkipped} skipped`);
		if (report.errors.length > 0)
			parts.push(
				`${report.errors.length} error${report.errors.length !== 1 ? "s" : ""}`,
			);
		const summary = parts.length > 0 ? parts.join(", ") : "Nothing was pasted";
		if (report.errors.length > 0) {
			showError("Paste incomplete", `${summary}.`);
		} else {
			showSuccess("Paste complete", `${summary}.`);
		}
	};

	const handlePaste = async () => {
		let osText: string;
		try {
			osText = await readClipboardText();
		} catch {
			osText = "";
		}
		try {
			const result = await pasteFromClipboard(
				props.database.path,
				isPgn() ? "pgn" : "chess_browser",
				osText,
			);
			if (result.status === "empty") {
				showError(
					"Nothing to paste",
					"Neither the system clipboard nor the app clipboard contains any PGN text.",
				);
				return;
			}
			if (result.status === "conflict") {
				const sources = result.sources!;
				setClipboardConflict({
					systemCount: sources.system.count,
					appCount: sources.app.count,
				});
				return;
			}
			if (result.report) {
				showIngestReport(result.report);
			}
		} catch (e) {
			showError("Paste failed", extractError(e).message);
		}
	};

	const handlePasteSource = async (source: ClipboardSource) => {
		const sources =
			source === "system"
				? [
						{
							sourceKind: "clipboard" as const,
							sourcePath: "",
							sourcePane: "system" as const,
							sourceIds: [],
							allGames: true,
							sourceName: "System clipboard",
							count: clipboardConflict()!.systemCount,
						},
					]
				: source === "app"
					? [
							{
								sourceKind: "clipboard" as const,
								sourcePath: "",
								sourcePane: "scratch" as const,
								sourceIds: [],
								allGames: true,
								sourceName: "App clipboard",
								count: clipboardConflict()!.appCount,
							},
						]
					: [
							{
								sourceKind: "clipboard" as const,
								sourcePath: "",
								sourcePane: "system" as const,
								sourceIds: [],
								allGames: true,
								sourceName: "System clipboard",
								count: clipboardConflict()!.systemCount,
							},
							{
								sourceKind: "clipboard" as const,
								sourcePath: "",
								sourcePane: "scratch" as const,
								sourceIds: [],
								allGames: true,
								sourceName: "App clipboard",
								count: clipboardConflict()!.appCount,
							},
						];
		setClipboardConflict(null);
		setGameTransfer({
			transfer: { version: 1, sources },
			destination: {
				kind: isPgn() ? "pgn" : "chess_browser",
				path: props.database.path,
				pane: null,
				name: props.database.name,
			},
			state: "confirm",
			reports: null,
			error: null,
		});
	};

	const transferSource = (): GameTransferPayload => {
		const all = allMatching();
		return {
			version: 1,
			sources: [
				{
					sourceKind: isPgn() ? "pgn" : "chess_browser",
					sourcePath: props.database.path,
					sourcePane: null,
					sourceIds: all ? [] : [...selection()],
					allGames: !!all,
					selector: all
						? { kind: "allMatching", filter: all.filterSnapshot }
						: null,
					sourceName: props.database.name,
					count: all ? selectedCount() : selection().size,
				},
			],
		};
	};

	const handleGameDrop = async (e: DragEvent) => {
		const source = readGameTransfer(e);
		if (
			!source ||
			source.sources.some(
				(s) =>
					s.sourcePath === props.database.path &&
					s.sourceKind === (isPgn() ? "pgn" : "chess_browser"),
			)
		)
			return;
		e.preventDefault();
		const destination = {
			kind: (isPgn() ? "pgn" : "chess_browser") as "pgn" | "chess_browser",
			path: props.database.path,
			pane: null,
			name: props.database.name,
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
					selector: item.selector ?? null,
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

	const handleEmptyContextMenu = (e: MouseEvent) => {
		if ((e.target as HTMLElement).closest(".data-table__row")) return;
		e.preventDefault();
		setEmptyContextMenu({ x: e.clientX, y: e.clientY });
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
					selector: source.selector ?? null,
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
			await refreshGames();
			await refreshEntities();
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

	const handleCreate = () => {
		const dbPath = encodeURIComponent(props.database.path);
		const format = isPgn() ? "&format=pgn" : "";
		const url = `/index.html?db=${dbPath}&new=1${format}`;
		const label = `game-new-${hashString(props.database.path)}-${Date.now()}`;
		openGameWindow(label, url, "New game");
	};
	const focusGames = () => {
		setActiveTab("games");
		requestAnimationFrame(() => {
			const scroll = gamesTableAreaRef?.querySelector<HTMLElement>(
				".data-table__scroll",
			);
			if (!scroll) return;
			scroll.focus();
			if (!isPgn()) {
				const total = totalCount();
				if (total === 0) return;
				const index = Math.min(
					Math.max(Math.floor(scroll.scrollTop / ROW_HEIGHT), 0),
					total - 1,
				);
				cacheVersion();
				const page = Math.floor(index / PAGE_SIZE);
				pageLoader.markWanted(page);
				pageLoader.fetchPage(page).catch(() => {});
				const game = pageCache.get(page)?.[index % PAGE_SIZE];
				if (game && !game.deleted) {
					handleSelectionChange(new Set([game.id]), index);
				}
				return;
			}
			const ids = sortedFilteredIds();
			if (ids.length === 0) return;
			const index = Math.min(
				Math.max(Math.floor(scroll.scrollTop / ROW_HEIGHT), 0),
				ids.length - 1,
			);
			handleSelectionChange(new Set([ids[index]]), index);
		});
	};

	useAction({ id: "db.focus-games", run: focusGames });
	useAction({
		id: "db.toggle-filter",
		run: () => setFilterOpen((prev) => !prev),
	});
	useAction({ id: "db.clear-filter", run: () => setActiveFilter({}) });
	useAction({
		id: "game.new-game",
		run: () => {
			if (getWindowKind() === "database") handleCreate();
		},
	});
	useAction({ id: "db.append-to-scratch", run: handleAppendToScratch });
	useAction({ id: "db.delete-games", run: handleDelete });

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

	return (
		<div class="database-pane">
			<Show when={rebuildProgress()}>
				{(progress) => (
					<StatusMessage variant="warning" class="status-message--standalone">
						Rebuilding position index: {progress().done.toLocaleString()} /{" "}
						{progress().total.toLocaleString()} games
						<button
							type="button"
							onClick={() =>
								cancelIndexRebuild(props.database.path).catch(() => {})
							}
						>
							Cancel
						</button>
					</StatusMessage>
				)}
			</Show>
			<DatabaseTabs
				value={activeTab()}
				onChange={setActiveTab}
				availableTabs={availableTabs()}
			/>
			<Show when={pgnErrors().length > 0}>
				<StatusMessage
					variant="warning"
					class="status-message--standalone"
					onDismiss={() => setPgnErrors([])}
					dismissLabel="Dismiss"
				>
					{pgnErrors().length} game{pgnErrors().length !== 1 ? "s" : ""} could
					not be parsed and {pgnErrors().length !== 1 ? "are" : "is"} not shown.
				</StatusMessage>
			</Show>
			<Show when={loadError()}>
				{(err) => (
					<StatusMessage
						variant="danger"
						class="status-message--standalone"
						title={openErrorTitle(err().code)}
						onDismiss={props.onClose}
						dismissLabel="Close"
					>
						{err().message}
					</StatusMessage>
				)}
			</Show>
			<Show when={!loadError()}>
				<div
					class="database-pane__tab-content"
					classList={{
						"database-pane__tab-content--active": activeTab() === "games",
					}}
				>
					<GamesToolbar
						dispatch={dispatch}
						filterOpen={filterOpen()}
						filterActive={filterActive()}
						selectionCount={selectedCount()}
						restoreMode={restoreMode()}
						deleting={deleting()}
						showFilter={!isPgn()}
						showCreateGame={true}
						showDelete={true}
					/>
					<Show when={filterOpen()}>
						<FilterDialog
							initialFilter={activeFilter()}
							onClose={() => setFilterOpen(false)}
							onApply={(filter) => setActiveFilter(filter)}
						/>
					</Show>
					<div
						class="database-pane__table-area"
						ref={gamesTableAreaRef}
						onContextMenu={handleEmptyContextMenu}
					>
						<Show when={loading()}>
							<LoadingState label="Loading games..." />
						</Show>
						<Show when={!loading() && filterLoading()}>
							<LoadingState label="Filtering games..." />
						</Show>
						<Show when={!loading() && !filterLoading()}>
							<GamesTable
								allGames={allGames()}
								displayIds={sortedFilteredIds()}
								rowCount={isPgn() ? allGames().length : totalCount()}
								getGameAt={(index) => {
									if (isPgn()) return allGames()[index];
									cacheVersion();
									const page = Math.floor(index / PAGE_SIZE);
									pageLoader.markWanted(page);
									pageLoader.fetchPage(page).catch(() => {});
									return pageCache.get(page)?.[index % PAGE_SIZE];
								}}
								selection={selection()}
								selectAllActive={!!allMatching()}
								columns={columns()}
								sortState={sortState()}
								lastClickedIndex={lastClickedIndex()}
								onSortChange={handleSortChange}
								onSelectionChange={(keys, index) => {
									setAllMatching(null);
									handleSelectionChange(keys, index);
								}}
								onToggleExclude={(id) => {
									const next = new Set(selection());
									if (next.has(id)) next.delete(id);
									else next.add(id);
									handleSelectionChange(next, lastClickedIndex());
								}}
								onSelectAll={() => {
									if (!isPgn()) {
										setAllMatching({
											filterSnapshot: activeFilter(),
											snapshotTotal: totalCount(),
										});
										handleSelectionChange(new Set(), null);
									} else {
										handleSelectionChange(
											new Set(allGames().map((g) => g.id)),
											null,
										);
									}
								}}
								onColumnResize={handleColumnResize}
								onColumnReorder={handleColumnReorder}
								onActivate={handleActivate}
								onDeleteKey={handleDelete}
								onCopyKey={handleCopy}
								onPasteKey={handlePaste}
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
										<strong>{props.database.name}</strong>? This permanently
										removes them from the PGN file and cannot be undone.
									</>
								}
								confirmLabel="Delete"
								busy={deleting()}
								busyTitle="Deleting..."
								busyMessage={
									<>
										Removing <strong>{deleteTarget()!.length}</strong> game
										{deleteTarget()!.length !== 1 ? "s" : ""} from{" "}
										<strong>{props.database.name}</strong>...
									</>
								}
								danger
								onConfirm={handleConfirmDelete}
								onCancel={() => setDeleteTarget(null)}
							/>
						</Show>
						<Show when={clipboardConflict()}>
							<ClipboardSourceDialog
								systemCount={clipboardConflict()!.systemCount}
								appCount={clipboardConflict()!.appCount}
								onSelect={handlePasteSource}
								onClose={() => setClipboardConflict(null)}
							/>
						</Show>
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
										onClick={() => {
											setEmptyContextMenu(null);
											dispatch("game.new-game");
										}}
									>
										<span class="context-menu__item-icon">
											<NewGameIcon size={14} />
										</span>
										<span class="context-menu__item-label">New game</span>
									</button>
									<button
										type="button"
										class="context-menu__item"
										onClick={() => {
											setEmptyContextMenu(null);
											dispatch("table.paste");
										}}
									>
										<span class="context-menu__item-icon">
											<PasteIcon size={14} />
										</span>
										<span class="context-menu__item-label">
											Paste from system clipboard
										</span>
									</button>
									<button
										type="button"
										class="context-menu__item"
										onClick={() => {
											setEmptyContextMenu(null);
											dispatch("table.paste");
										}}
									>
										<span class="context-menu__item-icon">
											<ClipboardPlusIcon size={14} />
										</span>
										<span class="context-menu__item-label">
											Paste from app scratch
										</span>
									</button>
									<button
										type="button"
										class="context-menu__item"
										onClick={() => {
											setEmptyContextMenu(null);
											setPropertiesOpen(true);
										}}
									>
										<span class="context-menu__item-icon">
											<InfoIcon size={14} />
										</span>
										<span class="context-menu__item-label">
											Database properties
										</span>
									</button>
								</ContextMenu>
							)}
						</Show>
						<Show when={propertiesOpen()}>
							<PropertiesDialog
								path={props.database.path}
								onClose={() => setPropertiesOpen(false)}
							/>
						</Show>
					</div>
					<StatusBar
						totalCount={isPgn() ? allGames().length : totalCount()}
						filteredCount={isPgn() ? derived().filtered.length : totalCount()}
						selectedCount={selectedCount()}
						filterActive={filterActive()}
						loading={loading()}
						filterLoading={filterLoading()}
					/>
				</div>
				<Show when={availableTabs().includes("players")}>
					<div
						class="database-pane__tab-content"
						classList={{
							"database-pane__tab-content--active": activeTab() === "players",
						}}
					>
						<Show
							when={playersLoading()}
							fallback={
								<EntityList
									entries={players()}
									onActivate={handleOpenPlayer}
									emptyMessage="No players found"
									countLabel="players"
								/>
							}
						>
							<LoadingState label="Loading players..." />
						</Show>
					</div>
				</Show>
				<Show when={availableTabs().includes("events")}>
					<div
						class="database-pane__tab-content"
						classList={{
							"database-pane__tab-content--active": activeTab() === "events",
						}}
					>
						<Show
							when={eventsLoading()}
							fallback={
								<EntityList
									entries={events()}
									onActivate={handleOpenEvent}
									emptyMessage="No events found"
									showYears
									countLabel="events"
								/>
							}
						>
							<LoadingState label="Loading events..." />
						</Show>
					</div>
				</Show>
			</Show>
		</div>
	);
}
