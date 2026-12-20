import {
	type Accessor,
	batch,
	createEffect,
	createMemo,
	createSignal,
	untrack,
} from "solid-js";
import { events as backendEvents } from "../../../bindings";
import type {
	CommandError,
	EntityEntry,
	GameFilter,
	GameRecord,
	OpenDatabase,
	PgnParseError,
} from "../../../commands";
import {
	cbhListEvents,
	cbhListPlayers,
	cbhQueryGames,
	extractError,
	listEvents,
	listPlayers,
	openDatabase,
	pgnParseErrors,
	pgnQueryGames,
	queryGames,
} from "../../../commands";
import { type SortState, useTauriEvent } from "../../../lib/composables";
import {
	adoptSnapshot,
	dropSnapshot,
	gamesFingerprint,
	type PaneSnapshot,
	peekSnapshot,
} from "../../../stores/dbPaneCache";
import { getWindowKind } from "../../../windowKind";
import type { DatabaseTab } from "../DatabaseTabs";

export const PAGE_SIZE = 500;
const MAX_CACHED_PAGES = 20;
const MAX_PAGE_FETCHES = 4;
const MAX_QUEUED_PAGE_FETCHES = 32;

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

interface GamesQueryOptions {
	sortState: Accessor<SortState<keyof GameRecord>>;
	activeTab: Accessor<DatabaseTab>;
	/** Clears the selection (and all-matching mode) for a new result set. */
	resetSelection: () => void;
	/** Switches the pane to the games tab when another database opens. */
	showGamesTab: () => void;
	/** The database's games changed on the backend (any window, any tool). */
	onGamesChanged: () => void;
}

/**
 * The games listing of the open database: open/load lifecycle and error
 * reporting, the paged row cache shared with `dbPaneCache` across database
 * switches, filter/sort queries, PGN parse errors, the player/event lists,
 * and reactions to backend change events.
 */
export function useGamesQuery(
	props: { database: OpenDatabase; initialFilter?: GameFilter },
	options: GamesQueryOptions,
) {
	const { sortState, activeTab } = options;
	const isPgn = () => props.database.kind === "pgn";
	const isChessbase = () => props.database.kind === "chessbase";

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
	const [filterLoading, setFilterLoading] = createSignal(false);
	const [activeFilter, setActiveFilter] = createSignal<GameFilter>({});
	const [loadError, setLoadError] = createSignal<CommandError | null>(null);
	const [loading, setLoading] = createSignal(true);
	const [players, setPlayers] = createSignal<EntityEntry[]>([]);
	const [events, setEvents] = createSignal<EntityEntry[]>([]);
	// Entity tabs start "loading" so a spinner shows until their first lazy
	// load completes; the pane load effect clears the flags for PGN, which
	// has no entity lists.
	const [playersLoading, setPlayersLoading] = createSignal(true);
	const [eventsLoading, setEventsLoading] = createSignal(true);
	const [pgnErrors, setPgnErrors] = createSignal<PgnParseError[]>([]);

	const reportOpenError = (error: unknown) => {
		const commandError = extractError(error);
		setLoadError(commandError);
		void backendEvents.databaseOpenFailed
			.emit({
				path: props.database.path,
				code: commandError.code,
				message: commandError.message,
			})
			.catch(() => {});
	};

	// A database deleted, renamed, or moved elsewhere (e.g. through another
	// window's explorer) breaks every further query against the old path.
	// Standalone database windows surface this through the error banner; in
	// the main window App owns the lifecycle and closes/follows instead.
	useTauriEvent(backendEvents.databasesChanged, (payload) => {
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
		options.resetSelection();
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
		options.showGamesTab();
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

	useTauriEvent(backendEvents.gamesChanged, (payload) => {
		if (payload.path === props.database.path) {
			options.onGamesChanged();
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
	useTauriEvent(backendEvents.dbCacheCleared, (payload) => {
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
						commandError.code === "incompatible_version" ||
						commandError.code === "newer_version")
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
		options.resetSelection();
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

	const filterActive = createMemo(() => hasFilter(activeFilter()));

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

	/**
	 * Row at `index` in the current filter/sort order, or undefined while
	 * its page loads. Reading it subscribes to cache updates and marks the
	 * page as on screen for the loader.
	 */
	const getGameAt = (index: number): GameRecord | undefined => {
		cacheVersion();
		const page = Math.floor(index / PAGE_SIZE);
		pageLoader.markWanted(page);
		pageLoader.fetchPage(page).catch(() => {});
		return pageCache.get(page)?.[index % PAGE_SIZE];
	};

	/** Position of a loaded game in the current order, or null when its
	 * page is not cached. */
	const findLoadedGame = (
		id: number,
	): { index: number; game: GameRecord } | null => {
		for (const [page, games] of pageCache.entries()) {
			const at = games.findIndex((g) => g.id === id);
			if (at >= 0) return { index: page * PAGE_SIZE + at, game: games[at] };
		}
		return null;
	};

	return {
		totalCount,
		loading,
		filterLoading,
		loadError,
		activeFilter,
		setActiveFilter,
		filterActive,
		pgnErrors,
		dismissPgnErrors: () => setPgnErrors([]),
		players,
		events,
		playersLoading,
		eventsLoading,
		refreshGames,
		getGameAt,
		findLoadedGame,
	};
}
