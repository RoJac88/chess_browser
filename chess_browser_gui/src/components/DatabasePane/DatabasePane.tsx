import { emit } from "@tauri-apps/api/event";
import {
	batch,
	createEffect,
	createMemo,
	createSignal,
	onCleanup,
	Show,
	untrack,
} from "solid-js";
import { useAction, useDispatch } from "../../actions";
import type { CommandError, IngestReport } from "../../commands";
import {
	appendGamesToAppClipboard,
	cancelIndexRebuild,
	cbhListEvents,
	cbhListPlayers,
	cbhQueryGames,
	clearAppClipboard,
	clipboardMoveGames,
	clipboardSystemList,
	copyGamesPgn,
	createDatabase,
	createMaintenanceTask,
	extractError,
	type GameSelector,
	getFileProperties,
	inspectGameTransfer,
	listDirectory,
	listEvents,
	listPlayers,
	openDatabase,
	pasteFromClipboard,
	pgnDeleteGames,
	pgnMatchingIds,
	pgnParseErrors,
	pgnQueryGames,
	queryGames,
	readClipboardText,
	type SelectionStats,
	selectionStats,
	type Task,
} from "../../commands";
import {
	DATABASES_CHANGED_EVENT,
	type DatabasesChangedPayload,
	DB_CACHE_CLEARED_EVENT,
	type DbCacheClearedPayload,
} from "../../fsEvents";
import { type GameTransferPayload, readGameTransfer } from "../../gameTransfer";
import {
	useColumnDefaults,
	useColumnWidths,
	usePersistedSort,
	useSelectionState,
	useTauriEvent,
} from "../../lib/composables";
import { showError, showInfo, showSuccess } from "../../notify";
import {
	adoptSnapshot,
	dropSnapshot,
	gamesFingerprint,
	type PaneSnapshot,
	peekSnapshot,
} from "../../stores/dbPaneCache";
import {
	createGameTransferTaskAuto,
	isActiveStatus,
	openTasksTab,
} from "../../stores/tasksStore";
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
	loadLastOpenedDir,
	pluralize,
	saveActiveTab,
	saveColumnOrder,
} from "../../utils";
import { openGameWindow } from "../../webview";
import { getWindowKind } from "../../windowKind";
import { FilePickerDialog } from "../FilePickerDialog";
import { ClipboardPlusIcon, InfoIcon, NewGameIcon, PasteIcon } from "../icons";
import { PropertiesDialog } from "../PropertiesDialog";
import { Button } from "../ui/Button";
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
	initialFilter?: GameFilter;
	onClose: () => void;
	isAppClipboard?: boolean;
	onConvertSuccess?: (db: OpenDatabase) => void;
}

function parseInitialFilterFromUrl(): GameFilter | null {
	try {
		const params = new URLSearchParams(window.location.search);
		const boardMode = params.get("boardMode");
		const boardFen = params.get("boardFen");
		if (boardMode === "exact" && boardFen) {
			return { boardMode: "exact", boardFen };
		}
	} catch {
		// ignore
	}
	return null;
}

function hasFilter(f: GameFilter): boolean {
	return Object.entries(f).some(([k, v]) => {
		if (k === "ignoreColors") return v === true;
		if (Array.isArray(v)) return v.length > 0;
		return v != null && v !== "" && !(typeof v === "number" && Number.isNaN(v));
	});
}

function openErrorTitle(code: string): string {
	if (code === "incompatible_version") return "Incompatible database";
	if (code === "database_not_found") return "Database deleted";
	if (code === "database_moved") return "Database moved";
	return "Could not open database";
}

/**
 * Structural equality of a validated page against its cached copy: same
 * rows, same ids, same soft-delete flags. Content edits inside a game do not
 * change these and are caught by the `games-changed` event instead.
 */
function sameGameIds(a: GameRecord[], b: GameRecord[]): boolean {
	if (a.length !== b.length) return false;
	for (let i = 0; i < a.length; i++) {
		if (a[i].id !== b[i].id || a[i].deleted !== b[i].deleted) return false;
	}
	return true;
}

export function DatabasePane(props: DatabasePaneProps) {
	let gamesTableAreaRef: HTMLDivElement | undefined;
	const [totalCount, setTotalCount] = createSignal(0);
	/**
	 * Live page cache. On switch-back this becomes the shared snapshot's
	 * page map (see `stores/dbPaneCache`), so ordinary fetching keeps the
	 * cross-switch cache fresh; rebinding (rather than clearing) is what
	 * preserves the previous database's pages for its return visit.
	 */
	let pageCache = new Map<number, GameRecord[]>();
	/** Snapshot currently backing `pageCache`, if any. */
	let paneSnapshot: PaneSnapshot | null = null;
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
	// Entity tabs start "loading" so a spinner shows until their first lazy
	// load completes; the pane load effect clears the flags for PGN, which
	// has no entity lists.
	const [playersLoading, setPlayersLoading] = createSignal(true);
	const [eventsLoading, setEventsLoading] = createSignal(true);
	const [pgnErrors, setPgnErrors] = createSignal<PgnParseError[]>([]);
	const [isOldCbdb, setIsOldCbdb] = createSignal(false);
	const [deleteTarget, setDeleteTarget] = createSignal<number[] | null>(null);
	const [deleting, setDeleting] = createSignal(false);
	const [clipboardConflict, setClipboardConflict] = createSignal<{
		systemCount: number;
		appCount: number;
	} | null>(null);
	const [emptyContextMenu, setEmptyContextMenu] = createSignal<{
		x: number;
		y: number;
	} | null>(null);
	const [propertiesOpen, setPropertiesOpen] = createSignal(false);
	const [importPickerOpen, setImportPickerOpen] = createSignal(false);
	const [exportPickerOpen, setExportPickerOpen] = createSignal(false);
	const [transferPending, setTransferPending] = createSignal(false);
	const [moving, setMoving] = createSignal(false);
	const [clearing, setClearing] = createSignal(false);
	const [appClearTarget, setAppClearTarget] = createSignal(false);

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
		// Forget cached views for paths that vanished or moved, no matter
		// which window owns the pane.
		for (const deleted of payload.deletedPaths) dropSnapshot(deleted);
		for (const rename of payload.renamedPaths) dropSnapshot(rename.from);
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
	const isChessbase = () => props.database.kind === "chessbase";

	const availableTabs = (): DatabaseTab[] => ["games", "players", "events"];

	let loadGeneration = 0;
	let queryGeneration = 0;
	let validationGeneration = 0;
	/** True while the current database's player/event lists are up to date. */
	let entitiesFresh = false;
	let entitiesInflight = false;

	createEffect(() => {
		const gen = ++loadGeneration;
		const path = props.database.path;

		// Reset transient state first. The two signal writes at the bottom
		// can nest-run the query/entity effects below (Solid propagates
		// synchronously), so everything they read or overwrite must be
		// settled before they fire.
		setLoadError(null);
		setAllMatching(null);
		clearSelection();
		setTotalCount(0);
		setPgnErrors([]);
		setPlayers([]);
		setEvents([]);
		pageCache = new Map<number, GameRecord[]>();
		paneSnapshot = null;
		entitiesFresh = false;
		entitiesInflight = false;

		// Read without registering dependencies: this effect also writes
		// activeFilter below, and a fresh {} is never ===-equal to the old
		// value, so a tracked read here would re-trigger this very effect
		// recursively until the stack overflows. Only the query effect may
		// track filter/sort.
		const initialFilter: GameFilter =
			props.initialFilter ?? parseInitialFilterFromUrl() ?? {};
		const warm = !!untrack(() =>
			peekSnapshot(path, gamesFingerprint(initialFilter, sortState())),
		);
		setActiveFilter(initialFilter);
		setActiveTab("games");
		setLoading(!warm);

		void (async () => {
			try {
				if (!isPgn() && !isChessbase()) {
					if (warm) return;
					// Cold open: probe the database first so a broken or
					// incompatible file surfaces as a proper error banner
					// before queries start hitting it.
					await openDatabase(path);
					if (gen !== loadGeneration) return;
				} else if (isChessbase()) {
					// ChessBase files are read-only file DBs like PGN — no
					// Database::open_reader probe (that expects a directory).
					// Validation happens lazily via cbhQueryGames; keep fast.
					if (warm) return;
				} else {
					refreshPgnErrors(path, gen);
				}
			} catch (err) {
				if (gen === loadGeneration) reportOpenError(err);
			} finally {
				if (gen === loadGeneration) setLoading(false);
			}
		})();
	});

	/** Banner for old cbdb format – danger variant to match cbh warning. */
	createEffect(() => {
		const path = props.database.path;
		const pgn = isPgn();
		const cbh = isChessbase();
		if (pgn || cbh) {
			setIsOldCbdb(false);
			return;
		}
		// Only cbdb databases have a format version; fetch properties.
		void getFileProperties(path)
			.then((props_) => {
				if (props.database.path !== path) return;
				setIsOldCbdb(props_.formatVersion !== null && !props_.formatCurrent);
			})
			.catch(() => {
				if (props.database.path !== path) return;
				setIsOldCbdb(false);
			});
	});

	useTauriEvent<Task>("task-updated", (task) => {
		if (task.targetPath !== props.database.path) return;
		if (task.kind !== "migrate") return;
		if (isActiveStatus(task.status)) return;
		void getFileProperties(props.database.path)
			.then((p) => setIsOldCbdb(p.formatVersion !== null && !p.formatCurrent))
			.catch(() => {});
	});

	/** Lazy status-banner data: which PGN sections failed to parse. */
	const refreshPgnErrors = (path: string, gen: number) => {
		pgnParseErrors(path)
			.then((errors) => {
				if (gen === loadGeneration) setPgnErrors(errors);
			})
			.catch(() => {});
	};

	const refreshGames = async () => {
		const gen = loadGeneration;
		try {
			if (isPgn()) refreshPgnErrors(props.database.path, gen);
			pageCache.clear();
			if (paneSnapshot) {
				// Refill happens when the page-0 fetch below commits.
				paneSnapshot.totalCount = 0;
				paneSnapshot.filled = false;
			}
			setCacheVersion((v) => v + 1);
			pageLoader.markWanted(0);
			await pageLoader.fetchPage(0);
			setLoadError(null);
		} catch (err) {
			if (gen === loadGeneration) reportOpenError(err);
		}
	};

	useTauriEvent<{ path?: string }>("games-changed", (payload) => {
		if (payload.path === props.database.path) {
			clearSelection();
			setDeleteTarget(null);
			void refreshGames();
			// Entity lists are memoized server-side and invalidated there on
			// every mutation; only refetch while an entity tab is visible —
			// otherwise the next tab activation loads fresh lists anyway.
			entitiesFresh = false;
			const tab = activeTab();
			if (tab === "players" || tab === "events") void loadEntities();
		}
	});

	// The properties dialog (here or in another window) cleared this
	// database's caches. Forget the snapshot immediately and rebuild the
	// visible view from fresh queries so stale rows never linger on screen.
	useTauriEvent<DbCacheClearedPayload>(DB_CACHE_CLEARED_EVENT, (payload) => {
		if (payload.path !== props.database.path) return;
		dropSnapshot(payload.path);
		entitiesFresh = false;
		const tab = activeTab();
		if (tab === "players" || tab === "events") void loadEntities();
		void refreshGames();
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
				return (
					isChessbase() ? cbhQueryGames : isPgn() ? pgnQueryGames : queryGames
				)(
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
									"[db-pane] page 0 returned no total despite rows; check queryGames includeTotal wiring",
								);
							}
							setTotalCount(result.total);
							if (paneSnapshot) {
								// Mirror into the shared snapshot so a later
								// switch-back hydrates from real data.
								paneSnapshot.totalCount = result.total;
								paneSnapshot.filled = true;
							}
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

	/**
	 * Compares the hydrated view against a fresh page-0 query. Structural
	 * drift (different total or different leading rows) drops the snapshot
	 * and falls back to the ordinary spinner-gated refresh; transient errors
	 * leave the cached view on screen, matching the page-fetch backoff
	 * policy, while hard failures (deleted/incompatible database) surface
	 * through the error banner.
	 */
	const validateSnapshot = (snapshot: PaneSnapshot, queryGen: number) => {
		const gen = ++validationGeneration;
		(isChessbase() ? cbhQueryGames : isPgn() ? pgnQueryGames : queryGames)(
			props.database.path,
			activeFilter(),
			0,
			PAGE_SIZE,
			sortState().column,
			sortState().direction === "desc",
			true,
		)
			.then((result) => {
				if (
					gen !== validationGeneration ||
					queryGen !== queryGeneration ||
					paneSnapshot !== snapshot
				) {
					return;
				}
				const cachedPage = snapshot.pages.get(0);
				if (
					result.total === snapshot.totalCount &&
					cachedPage !== undefined &&
					sameGameIds(result.games, cachedPage)
				) {
					return;
				}
				dropSnapshot(props.database.path);
				const fresh = adoptSnapshot(props.database.path, snapshot.fingerprint);
				pageCache = fresh.pages;
				paneSnapshot = fresh;
				setTotalCount(0);
				setFilterLoading(true);
				pageLoader.markWanted(0);
				void pageLoader
					.fetchPage(0)
					.finally(() => {
						if (queryGen === queryGeneration) setFilterLoading(false);
					})
					.catch(() => {});
			})
			.catch((err) => {
				const commandError = extractError(err);
				if (
					queryGen === queryGeneration &&
					(commandError.code === "database_not_found" ||
						commandError.code === "incompatible_version")
				) {
					reportOpenError(commandError);
				}
			});
	};

	createEffect(() => {
		// Tracking the path is what re-runs this effect on every database
		// switch — including switches where filter and sort did not change.
		const path = props.database.path;
		activeFilter();
		sortState();
		const queryGen = ++queryGeneration;
		const snapshot = adoptSnapshot(
			path,
			gamesFingerprint(activeFilter(), sortState()),
		);
		pageCache = snapshot.pages;
		paneSnapshot = snapshot;
		setCacheVersion((v) => v + 1);
		setAllMatching(null);
		clearSelection();
		if (snapshot.filled) {
			// Returning to a recently used database: show remembered rows
			// immediately, then quietly revalidate page 0 so external
			// modifications are caught on the next visit cycle.
			batch(() => {
				setTotalCount(snapshot.totalCount);
				setFilterLoading(false);
			});
			void validateSnapshot(snapshot, queryGen);
			return;
		}
		snapshot.pages.clear();
		snapshot.totalCount = 0;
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
		return {
			displayIds: [] as number[],
			filterActive: hasFilter(activeFilter()),
		};
	});

	/**
	 * Player and event lists load on first tab activation instead of at pane
	 * open: both are whole-table aggregations whose cost scales with the
	 * database, and gating the games table on them made every large-database
	 * open pay for tabs that were never opened. The backend memoizes these
	 * lists per path, so later activations — including after switching back
	 * to this database in any window — resolve almost instantly. Both lists
	 * load together to keep their tabs consistent.
	 */
	const loadEntities = async () => {
		if (entitiesFresh || entitiesInflight) return;
		entitiesInflight = true;
		const gen = loadGeneration;
		batch(() => {
			setPlayersLoading(true);
			setEventsLoading(true);
		});
		try {
			const [playerEntries, eventEntries] = await Promise.all([
				(isChessbase() ? cbhListPlayers : listPlayers)(props.database.path),
				(isChessbase() ? cbhListEvents : listEvents)(props.database.path),
			]);
			if (gen !== loadGeneration) return;
			batch(() => {
				setPlayers(playerEntries);
				setEvents(eventEntries);
				setPlayersLoading(false);
				setEventsLoading(false);
			});
			entitiesFresh = true;
		} catch {
			// Keep whatever the tabs showed before; the next activation
			// retries. Matches the previous refresh error policy.
			if (gen === loadGeneration) {
				setPlayersLoading(false);
				setEventsLoading(false);
			}
		} finally {
			entitiesInflight = false;
		}
	};

	createEffect(() => {
		const tab = activeTab();
		if (tab === "players" || tab === "events") void loadEntities();
	});

	const filterActive = () => derived().filterActive;

	/** The selection as a backend selector, or null when nothing is selected. */
	const currentSelector = (): GameSelector | null => {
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
		const game = [...pageCache.values()].flat().find((g) => g.id === id);
		if (game?.deleted) return;
		const dbPath = encodeURIComponent(props.database.path);
		const format = isChessbase()
			? "&format=chessbase"
			: isPgn()
				? "&format=pgn"
				: "";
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

	const handleDelete = async () => {
		if (isChessbase()) return;
		if (isPgn()) {
			const all = allMatching();
			if (all) {
				// Resolve the filtered set server-side; `selection` holds
				// exclusions while all-matching mode is active.
				try {
					const ids = await pgnMatchingIds(props.database.path, {
						kind: "allMatching",
						filter: all.filterSnapshot,
						excludeIds: [...selection()],
					});
					if (ids.length === 0) return;
					setDeleteTarget(ids);
				} catch (e) {
					showError("Operation failed", extractError(e).message);
				}
				return;
			}
			// PGN ids are dense file ordinals, so the selection itself is the
			// full delete set — no need to resolve it against cached rows.
			const ids = [...selection()];
			if (ids.length === 0) return;
			setDeleteTarget(ids);
			return;
		}

		const sel = currentSelector();
		if (!sel) return;

		const doRestore = restoreMode();
		createMaintenanceTask(
			doRestore ? "restore-games" : "delete-games",
			props.database.path,
			sel,
		)
			.then(() => openTasksTab())
			.catch((e) => showError("Operation failed", extractError(e).message));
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
		if (props.isAppClipboard) {
			await handleMoveToSystem();
			return;
		}
		const sel = currentSelector();
		if (!sel) return;
		try {
			const format = isChessbase()
				? "chessbase"
				: isPgn()
					? "pgn"
					: "chess_browser";
			const result = await copyGamesPgn(props.database.path, format, sel);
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

	const handleAppendToAppClipboard = async () => {
		const sel = currentSelector();
		if (!sel) return;
		try {
			const format = isChessbase()
				? "chessbase"
				: isPgn()
					? "pgn"
					: "chess_browser";
			const count = await appendGamesToAppClipboard(
				props.database.path,
				format,
				sel,
			);
			if (count === 0) {
				showError("Nothing to append", "No appendable games are selected.");
				return;
			}
			showSuccess(
				"Appended to app clipboard",
				`${count} ${pluralize(count, "game")} appended to the app clipboard.`,
			);
		} catch (e) {
			showError("Append failed", extractError(e).message);
		}
	};

	const handleMoveToSystem = async () => {
		if (!props.isAppClipboard) return;
		let ids: number[];
		const all = allMatching();
		if (all) {
			try {
				ids = await pgnMatchingIds(props.database.path, {
					kind: "allMatching",
					filter: all.filterSnapshot,
					excludeIds: [...selection()],
				});
			} catch (e) {
				showError("Operation failed", extractError(e).message);
				return;
			}
		} else {
			ids = [...selection()];
		}
		if (ids.length === 0 || moving()) return;
		setMoving(true);
		try {
			const result = await clipboardMoveGames("app", ids);
			if (result.writeBackFailed) {
				showError(
					"Move incomplete",
					`${result.moved} ${pluralize(result.moved, "game")} could not be moved to the system clipboard, so they were left in the app clipboard.`,
				);
			} else {
				showSuccess(
					"Move",
					`${result.moved} ${pluralize(result.moved, "game")} moved to the system clipboard.`,
				);
			}
			clearSelection();
			setDeleteTarget(null);
		} catch (e) {
			showError("Move failed", extractError(e).message);
		} finally {
			setMoving(false);
		}
	};

	const handlePasteAllSystemToApp = async () => {
		if (!props.isAppClipboard || moving()) return;
		try {
			const system = await clipboardSystemList();
			const ids = system.games.map((g) => g.id);
			if (ids.length === 0) {
				showInfo(
					"Nothing to paste",
					"The system clipboard is empty – nothing to move to the app clipboard.",
				);
				return;
			}
			setMoving(true);
			const result = await clipboardMoveGames("system", ids);
			if (result.writeBackFailed) {
				showError(
					"Move incomplete",
					`${result.moved} ${pluralize(result.moved, "game")} copied to the app clipboard, but the system clipboard could not be rewritten. Nothing was lost.`,
				);
			} else {
				showSuccess(
					"Move",
					`${result.moved} ${pluralize(result.moved, "game")} moved to the app clipboard.`,
				);
			}
			clearSelection();
			setDeleteTarget(null);
		} catch (e) {
			showError("Move failed", extractError(e).message);
		} finally {
			setMoving(false);
		}
	};

	const handleClearAppClipboard = () => {
		if (!props.isAppClipboard) return;
		if (totalCount() === 0) return;
		setAppClearTarget(true);
	};

	const handleConfirmClearAppClipboard = async () => {
		if (!appClearTarget() || clearing()) return;
		setClearing(true);
		try {
			await clearAppClipboard();
			setAppClearTarget(false);
			clearSelection();
			showSuccess("Cleared", "The app clipboard has been cleared.");
		} catch (e) {
			showError("Clear failed", extractError(e).message);
			setAppClearTarget(false);
		} finally {
			setClearing(false);
		}
	};

	const handleMigrate = () => {
		createMaintenanceTask("migrate", props.database.path)
			.then(() => openTasksTab())
			.catch((e) =>
				showError("Could not start upgrade", extractError(e).message),
			);
	};

	const handleConvertToCbdb = async () => {
		if (!isChessbase()) return;
		const cbhPath = props.database.path;
		const lastSlash = Math.max(
			cbhPath.lastIndexOf("/"),
			cbhPath.lastIndexOf("\\"),
		);
		const parent = lastSlash >= 0 ? cbhPath.slice(0, lastSlash) : ".";
		const fileName = lastSlash >= 0 ? cbhPath.slice(lastSlash + 1) : cbhPath;
		const stem = fileName.replace(/\.cbh$/i, "");
		const destName = stem;
		const destPath = `${parent}/${destName}.cbdb`;
		const barePath = `${parent}/${destName}`;

		// Check bare and .cbdb directories exist (files without ext do not block)
		try {
			const entries = await listDirectory(parent);
			const hasBareDir = entries.some(
				(e) =>
					e.path === barePath &&
					(e.entry_type === "directory" || e.entry_type === "database"),
			);
			const hasCbdbDir = entries.some(
				(e) => e.path === destPath && e.entry_type === "database",
			);
			// Also check if destPath exists as file (should not happen, but treat as exists)
			const hasDest = entries.some((e) => e.path === destPath);
			if (hasBareDir || hasCbdbDir || hasDest) {
				showError(
					"Convert failed",
					`A directory named "${destName}" or "${destName}.cbdb" already exists in "${parent}".`,
				);
				return;
			}
		} catch {
			// If listing fails, fall through to createDatabase which will report exists
		}

		try {
			await createDatabase(parent, destName);
		} catch (e) {
			showError("Convert failed", extractError(e).message);
			return;
		}

		// Switch to the new CBDB (frontend exclusive)
		const newDb: OpenDatabase = {
			path: destPath,
			name: destName,
			kind: "chess_browser",
		};
		props.onConvertSuccess?.(newDb);
		if (!props.onConvertSuccess) {
			// Fallback: close current and rely on parent to handle via event
			props.onClose();
		}

		// Create import task CBH -> CBDB, same as drag onto CBDB
		try {
			const inspected = await inspectGameTransfer([
				{
					sourceKind: "chessbase",
					sourcePath: cbhPath,
					sourcePane: null,
					sourceIds: [],
					allGames: true,
					selector: null,
					sourceName: props.database.name,
				},
			]);
			await createGameTransferTaskAuto(
				{
					sources: [
						{
							sourceKind: "chessbase",
							sourcePath: cbhPath,
							sourcePane: null,
							sourceIds: inspected[0].sourceIds,
							allGames: true,
							selector: null,
							sourceName: props.database.name,
						},
					],
					destinationKind: "chess_browser",
					destinationPath: destPath,
					destinationPane: null,
					destinationName: destName,
				},
				inspected[0].count,
			);
			openTasksTab();
		} catch (e) {
			showError("Import failed", extractError(e).message);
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
		if (isChessbase()) return;
		if (props.isAppClipboard) {
			await handlePasteAllSystemToApp();
			return;
		}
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
		if (isChessbase()) return;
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
								sourcePane: "app" as const,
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
								sourcePane: "app" as const,
								sourceIds: [],
								allGames: true,
								sourceName: "App clipboard",
								count: clipboardConflict()!.appCount,
							},
						];
		setClipboardConflict(null);
		createGameTransferTaskAuto(
			{
				sources: sources.map((source) => ({
					sourceKind: source.sourceKind,
					sourcePath: source.sourcePath,
					sourcePane: source.sourcePane,
					sourceIds: source.sourceIds,
					allGames: source.allGames,
					selector: null,
					sourceName: source.sourceName,
				})),
				destinationKind: isPgn() ? "pgn" : "chess_browser",
				destinationPath: props.database.path,
				destinationPane: null,
				destinationName: props.database.name,
			},
			sources.reduce((sum, source) => sum + source.count, 0),
		)
			.then(() => openTasksTab())
			.catch((e) =>
				showError("Could not start import", extractError(e).message),
			);
	};

	const transferSource = (): GameTransferPayload => {
		const all = allMatching();
		return {
			version: 1,
			sources: [
				{
					sourceKind: isChessbase()
						? "chessbase"
						: isPgn()
							? "pgn"
							: "chess_browser",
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
		if (isChessbase()) return;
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
		if (transferPending()) return;
		setTransferPending(true);
		showInfo(
			"Preparing import…",
			`${source.sources.length} source(s) → ${props.database.name}`,
		);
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
			await createGameTransferTaskAuto(
				{
					sources: source.sources.map((item, index) => ({
						sourceKind: item.sourceKind,
						sourcePath: item.sourcePath,
						sourcePane: item.sourcePane,
						sourceIds: inspected[index].sourceIds,
						allGames: item.allGames,
						selector: item.selector ?? null,
						sourceName: item.sourceName,
					})),
					destinationKind: isPgn() ? "pgn" : "chess_browser",
					destinationPath: props.database.path,
					destinationPane: null,
					destinationName: props.database.name,
				},
				inspected.reduce((sum, item) => sum + item.count, 0),
			);
			openTasksTab();
		} catch (error) {
			showError("Import unavailable", extractError(error).message);
		} finally {
			setTransferPending(false);
		}
	};

	const handleEmptyContextMenu = (e: MouseEvent) => {
		if ((e.target as HTMLElement).closest(".data-table__row")) return;
		e.preventDefault();
		setEmptyContextMenu({ x: e.clientX, y: e.clientY });
	};

	const handleImportPick = async (paths: string[]) => {
		if (isChessbase()) return;
		setImportPickerOpen(false);
		if (paths.length === 0) return;
		if (transferPending()) return;
		const currentKind = isPgn() ? "pgn" : "chess_browser";
		const sources = paths
			.filter((p) => {
				const lower = p.toLowerCase();
				const kind = lower.endsWith(".pgn") ? "pgn" : "chess_browser";
				return !(p === props.database.path && kind === currentKind);
			})
			.map((p) => {
				const lower = p.toLowerCase();
				const kind = lower.endsWith(".pgn") ? "pgn" : "chess_browser";
				const name = p.split(/[\\/]/).pop() ?? p;
				return {
					sourceKind: kind as "pgn" | "chess_browser",
					sourcePath: p,
					sourcePane: null as null,
					sourceIds: [] as number[],
					allGames: true,
					selector: null as null,
					sourceName: name,
				};
			});
		if (sources.length === 0) return;
		setTransferPending(true);
		showInfo(
			"Preparing import…",
			`${sources.length} source(s) → ${props.database.name}`,
		);
		try {
			const inspected = await inspectGameTransfer(
				sources.map((s) => ({
					sourceKind: s.sourceKind,
					sourcePath: s.sourcePath,
					sourcePane: s.sourcePane,
					sourceIds: s.sourceIds,
					allGames: s.allGames,
					selector: s.selector,
					sourceName: s.sourceName,
				})),
			);
			await createGameTransferTaskAuto(
				{
					sources: sources.map((s, i) => ({
						sourceKind: s.sourceKind,
						sourcePath: s.sourcePath,
						sourcePane: s.sourcePane,
						sourceIds: inspected[i].sourceIds,
						allGames: s.allGames,
						selector: s.selector,
						sourceName: s.sourceName,
					})),
					destinationKind: currentKind,
					destinationPath: props.database.path,
					destinationPane: null,
					destinationName: props.database.name,
				},
				inspected.reduce((sum, item) => sum + item.count, 0),
			);
			openTasksTab();
		} catch (error) {
			showError("Import unavailable", extractError(error).message);
		} finally {
			setTransferPending(false);
		}
	};

	const handleExportPick = async (destPath: string) => {
		setExportPickerOpen(false);
		const sel = currentSelector();
		if (!sel) return;
		const lower = destPath.toLowerCase();
		const destKind = lower.endsWith(".pgn") ? "pgn" : "chess_browser";
		const currentKind = isPgn() ? "pgn" : "chess_browser";
		if (destPath === props.database.path && destKind === currentKind) return;
		const destName = destPath.split(/[\\/]/).pop() ?? destPath;
		// Build source from current selection (mirrors transferSource)
		const transfer = transferSource();
		const src = transfer.sources[0];
		const source = {
			sourceKind: src.sourceKind,
			sourcePath: src.sourcePath,
			sourcePane: src.sourcePane,
			sourceIds: src.sourceIds,
			allGames: src.allGames,
			selector: src.selector ?? null,
			sourceName: src.sourceName,
		};
		try {
			const inspected = await inspectGameTransfer([source]);
			await createGameTransferTaskAuto(
				{
					sources: [
						{
							sourceKind: source.sourceKind,
							sourcePath: source.sourcePath,
							sourcePane: source.sourcePane,
							sourceIds: inspected[0].sourceIds,
							allGames: source.allGames,
							selector: source.selector,
							sourceName: source.sourceName,
						},
					],
					destinationKind: destKind,
					destinationPath: destPath,
					destinationPane: null,
					destinationName: destName,
				},
				inspected[0].count,
			);
			openTasksTab();
		} catch (error) {
			showError("Export unavailable", extractError(error).message);
		}
	};

	const handleCreate = () => {
		if (isChessbase()) {
			showError(
				"Read-only database",
				"ChessBase databases are read-only — create a new game in the clipboard or a writable database.",
			);
			return;
		}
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
	useAction({
		id: "db.append-to-app-clipboard",
		run: handleAppendToAppClipboard,
	});
	useAction({
		id: "db.delete-games",
		when: () => !isChessbase(),
		run: handleDelete,
	});
	useAction({
		id: "db.import",
		when: () => !isChessbase(),
		run: () => setImportPickerOpen(true),
	});
	useAction({
		id: "db.export-selection",
		when: () => !!currentSelector(),
		run: () => setExportPickerOpen(true),
	});
	useAction({ id: "db.open-properties", run: () => setPropertiesOpen(true) });
	// App clipboard peculiarities (frontend-only)
	useAction({
		id: "clipboard.move-games",
		when: () => !!props.isAppClipboard,
		run: handleMoveToSystem,
	});
	useAction({
		id: "clipboard.clear-app-clipboard",
		when: () => !!props.isAppClipboard,
		run: handleClearAppClipboard,
	});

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
			<Show when={isChessbase()}>
				<StatusMessage
					variant="warning"
					class="status-message--standalone"
					actions={
						<Button variant="cancel" size="sm" onClick={handleConvertToCbdb}>
							Convert to cbdb
						</Button>
					}
				>
					This ChessBase database is read-only.
				</StatusMessage>
			</Show>
			<Show when={isOldCbdb() || loadError()?.code === "incompatible_version"}>
				<StatusMessage
					variant="danger"
					class="status-message--standalone"
					actions={
						<>
							<Show when={isOldCbdb()}>
								<Button variant="primary" size="sm" onClick={handleMigrate}>
									Upgrade format
								</Button>
							</Show>
							<Button
								variant="ghost"
								size="sm"
								onClick={() => {
									if (loadError()?.code === "incompatible_version") {
										props.onClose();
									} else {
										setIsOldCbdb(false);
									}
								}}
							>
								Close
							</Button>
						</>
					}
				>
					This database requires an upgrade to the current format.
				</StatusMessage>
			</Show>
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
					<Show when={err().code !== "incompatible_version"} fallback={null}>
						<StatusMessage
							variant="danger"
							class="status-message--standalone"
							title={openErrorTitle(err().code)}
							onDismiss={props.onClose}
							dismissLabel="Close"
						>
							{err().message}
						</StatusMessage>
					</Show>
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
						showFilter={true}
						showCreateGame={!isChessbase()}
						showDelete={!isChessbase()}
						showCopy={!props.isAppClipboard}
						showAppend={!props.isAppClipboard}
						showPaste={!isChessbase() && !props.isAppClipboard}
						showImport={!isChessbase()}
						showMoveToSystem={!!props.isAppClipboard}
						showClearAppClipboard={!!props.isAppClipboard}
						moving={moving()}
						clearing={clearing()}
						totalCount={totalCount()}
					/>
					<Show when={filterOpen()}>
						<FilterDialog
							initialFilter={activeFilter()}
							onClose={() => setFilterOpen(false)}
							onApply={(filter) => setActiveFilter(filter)}
							showBoard={!isPgn()}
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
								allGames={[]}
								displayIds={[]}
								rowCount={totalCount()}
								getGameAt={(index) => {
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
									setAllMatching({
										filterSnapshot: activeFilter(),
										snapshotTotal: totalCount(),
									});
									handleSelectionChange(new Set(), null);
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
						<Show when={appClearTarget()}>
							<ConfirmDialog
								title="Clear app clipboard"
								message="This will permanently remove all games from the app clipboard. This cannot be undone."
								confirmLabel="Clear"
								busy={clearing()}
								busyTitle="Clearing..."
								busyMessage="Emptying the app clipboard..."
								danger
								onConfirm={handleConfirmClearAppClipboard}
								onCancel={() => setAppClearTarget(false)}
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
									<Show when={!isChessbase()}>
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
									</Show>
									<Show when={!isChessbase()}>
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
												Paste from app clipboard
											</span>
										</button>
									</Show>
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
						<Show when={importPickerOpen()}>
							<FilePickerDialog
								title="Import databases"
								initialPath={null}
								fallbackPath={loadLastOpenedDir()}
								filter={(e) =>
									e.entry_type === "directory" ||
									e.entry_type === "database" ||
									e.entry_type === "pgn_file"
								}
								selectableTypes={["database", "pgn_file"]}
								emptyMessage="No databases here"
								multiSelect
								excludePaths={[props.database.path]}
								onSelect={() => {}}
								onSelectMultiple={handleImportPick}
								onClose={() => setImportPickerOpen(false)}
							/>
						</Show>
						<Show when={exportPickerOpen()}>
							<FilePickerDialog
								title="Export selection"
								initialPath={null}
								fallbackPath={loadLastOpenedDir()}
								filter={(e) =>
									e.entry_type === "directory" ||
									e.entry_type === "database" ||
									e.entry_type === "pgn_file"
								}
								selectableTypes={["database", "pgn_file"]}
								emptyMessage="No destinations here"
								excludePaths={[props.database.path]}
								onSelect={handleExportPick}
								onClose={() => setExportPickerOpen(false)}
							/>
						</Show>
					</div>
					<StatusBar
						totalCount={totalCount()}
						filteredCount={totalCount()}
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
