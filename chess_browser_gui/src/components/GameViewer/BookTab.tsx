import {
	createEffect,
	createMemo,
	createSignal,
	For,
	onCleanup,
	Show,
} from "solid-js";
import { events } from "../../bindings";
import {
	type BookIndexStatus,
	type BookMoveStats,
	type BookPositionStats,
	bookIndexStatus,
	bookMoves,
	createMaintenanceTask,
	extractError,
} from "../../commands";
import { displayNameFromPath } from "../../fsEvents";
import {
	cachedBookStats,
	dropBookStatsForPath,
	storeBookStats,
} from "../../lib/bookCache";
import { useTauriEvent } from "../../lib/composables";
import { showError } from "../../notify";
import { useConfig } from "../../stores/configStore";
import { useGameStore } from "../../stores/gameStore";
import { isActiveStatus, useTasks } from "../../stores/tasksStore";
import { openDatabaseWindow } from "../../webview";
import { Button } from "../ui/Button";
import { EmptyState } from "../ui/EmptyState";
import { LoadingState } from "../ui/LoadingState";
import { ResultMeter } from "../ui/ResultMeter";
import { OpeningLabel } from "./OpeningLabel";
import "./BookTab.css";

const START_FEN = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

type BookSortColumn = "games" | "results" | "avg" | "perf";

const BOOK_SORT_COLUMNS: {
	key: BookSortColumn;
	label: string;
	numeric?: boolean;
}[] = [
	{ key: "games", label: "Games" },
	{ key: "results", label: "Results" },
	{ key: "avg", label: "Avg", numeric: true },
	{ key: "perf", label: "Perf", numeric: true },
];
type SortDirection = "asc" | "desc";

interface BookTabProps {
	/** Preview the move on the board while a row is hovered/focused. */
	onHoverMove: (uci: string | null) => void;
	/** Advance the main line, extend it, or insert the move as a variation. */
	onPlayMove: (uci: string) => void;
}

interface NoticeView {
	kind: "info" | "warning";
	title: string;
	message?: string;
	actionLabel?: string;
	onAction?: () => void;
}

interface ReadyView {
	kind: "ready";
	stats: BookPositionStats;
	/** True while the index is dirty or has pending edits (browse-stale). */
	stale: boolean;
	staleMessage?: string;
	staleDirty: boolean;
}

function formatCount(value: number): string {
	return value.toLocaleString();
}

function scoreForMove(move: BookMoveStats): number {
	const decided = move.whiteWins + move.draws + move.blackWins;
	if (decided === 0) return 0;
	return (move.whiteWins + 0.5 * move.draws) / decided;
}

function compareNullable(
	a: number | null | undefined,
	b: number | null | undefined,
): number {
	const aNull = a == null;
	const bNull = b == null;
	if (aNull && bNull) return 0;
	if (aNull) return 1;
	if (bNull) return -1;
	return (a as number) - (b as number);
}

export function BookTab(props: BookTabProps) {
	const gameStore = useGameStore();
	const configStore = useConfig();
	const tasks = useTasks();

	const referencePath = () => configStore.config()?.referenceDatabase ?? null;
	const referenceName = () =>
		referencePath() ? displayNameFromPath(referencePath()!) : null;
	const isStartPosition = () => gameStore.currentFen() === START_FEN;

	const handleViewGames = () => {
		const path = referencePath();
		const fen = gameStore.currentFen();
		if (!path || !fen || fen === START_FEN) return;
		openDatabaseWindow(path, { boardMode: "exact", boardFen: fen });
	};

	// --- Reference-database index status -----------------------------------
	// Probed whenever the tab mounts (it is only mounted while active), when
	// the reference database changes, and after a book-relevant mutation
	// (`games-changed` fires for edits, imports and index builds).
	const [status, setStatus] = createSignal<BookIndexStatus | null>(null);
	const [statusError, setStatusError] = createSignal<string | null>(null);

	const refreshStatus = async () => {
		const path = referencePath();
		if (!path) {
			setStatus(null);
			setStatusError(null);
			return;
		}
		try {
			setStatus(await bookIndexStatus(path));
			setStatusError(null);
		} catch (e) {
			setStatus(null);
			setStatusError(extractError(e).message);
		}
	};

	createEffect(() => {
		void referencePath();
		void refreshStatus();
	});

	useTauriEvent(events.gamesChanged, (payload) => {
		const path = referencePath();
		if (path && payload.path === path) {
			dropBookStatsForPath(path);
			void refreshStatus();
		}
	});

	// --- Actions -------------------------------------------------------------
	const openSettings = () => {
		void events.cbOpenSettings
			.emit()
			.catch((e) =>
				showError("Could not open settings", extractError(e).message),
			);
	};

	const startBuildPositions = async () => {
		const path = referencePath();
		if (!path) return;
		try {
			await createMaintenanceTask("build-positions", path);
		} catch (e) {
			showError("Could not build index", extractError(e).message);
		}
	};

	const startBuildBookCache = async () => {
		const path = referencePath();
		if (!path) return;
		try {
			await createMaintenanceTask("build-book-cache", path);
		} catch (e) {
			showError("Could not build book cache", extractError(e).message);
		}
	};

	// Rebuild detection: any active reindex/build task on the
	// reference database puts the tab in a loading state, whatever window
	// started it (the task store is hydrated globally). `build-book-cache`
	// hard-blocks the tab: no book query is issued while it runs.
	const rebuildTask = () =>
		tasks
			.tasks()
			.find(
				(task) =>
					task.targetPath === referencePath() &&
					(task.kind === "reindex" ||
						task.kind === "build-indexes" ||
						task.kind === "build-positions" ||
						task.kind === "build-mask" ||
						task.kind === "build-book-cache") &&
					isActiveStatus(task.status),
			);

	// --- Per-position statistics (latest-wins, cached, debounced) ---------
	const [stats, setStats] = createSignal<BookPositionStats | null>(null);
	const [loading, setLoading] = createSignal(false);
	const [fetchError, setFetchError] = createSignal<string | null>(null);

	/** Trailing debounce for uncached positions: fast scrolling through the
	 * first moves coalesces into one backend call per pause. Cache hits
	 * bypass the timer and resolve synchronously. */
	const BOOK_FETCH_DEBOUNCE_MS = 120;
	// Latest-wins generation: only the newest request may commit. Effect
	// re-runs bump it, so superseded responses (including backend calls the
	// auto-cancel did not catch in time) are dropped.
	let bookRequestSeq = 0;

	createEffect(() => {
		const path = referencePath();
		const fen = gameStore.currentFen();
		const indexStatus = status();
		if (!path || !fen || !indexStatus || indexStatus.state === "missing") {
			setStats(null);
			setLoading(false);
			setFetchError(null);
			return;
		}
		// Hard block: until the v5 book columns are backfilled (or a
		// backfill task is running, covered by `rebuildTask`), no query is
		// issued at all — the view shows the loader/notice instead.
		if (!indexStatus.bookStartReady || rebuildTask()) {
			setStats(null);
			setLoading(false);
			return;
		}

		const cached = cachedBookStats(path, fen);
		if (cached) {
			setStats(cached);
			setFetchError(null);
			setLoading(false);
			return;
		}

		const seq = ++bookRequestSeq;
		setLoading(true);
		setFetchError(null);
		const timer = setTimeout(() => {
			bookMoves(path, fen)
				.then((result) => {
					if (seq !== bookRequestSeq) return;
					storeBookStats(path, fen, result);
					setStats(result);
				})
				.catch((e) => {
					if (seq !== bookRequestSeq) return;
					const err = extractError(e);
					// Superseded scans abort backend-side with `cancelled`
					// (auto-cancel-previous-for-path); never surface those.
					if (err.code === "cancelled") return;
					setStats(null);
					setFetchError(err.message);
				})
				.finally(() => {
					if (seq !== bookRequestSeq) return;
					setLoading(false);
				});
		}, BOOK_FETCH_DEBOUNCE_MS);
		onCleanup(() => {
			clearTimeout(timer);
		});
	});

	// --- Sorting -------------------------------------------------------------
	const [sortColumn, setSortColumn] = createSignal<BookSortColumn>("games");
	const [sortDirection, setSortDirection] = createSignal<SortDirection>("desc");

	const handleSort = (col: BookSortColumn) => {
		if (sortColumn() === col) {
			setSortDirection((d) => (d === "asc" ? "desc" : "asc"));
		} else {
			setSortColumn(col);
			setSortDirection("desc");
		}
	};

	const sortedMoves = createMemo(() => {
		const data = stats();
		if (!data) return [];
		const col = sortColumn();
		const dir = sortDirection();
		const factor = dir === "asc" ? 1 : -1;
		return [...data.moves].sort((a, b) => {
			let cmp = 0;
			switch (col) {
				case "games":
					cmp = a.games - b.games;
					break;
				case "results":
					cmp = scoreForMove(a) - scoreForMove(b);
					break;
				case "avg":
					cmp = compareNullable(a.avgRating, b.avgRating);
					// compareNullable puts nulls last (1); keep that for both dirs
					// but flip non-null comparison via factor, then fix null ordering
					if (a.avgRating == null || b.avgRating == null) {
						// already nulls-last regardless of direction
						return cmp;
					}
					break;
				case "perf":
					cmp = compareNullable(a.performance, b.performance);
					if (a.performance == null || b.performance == null) {
						return cmp;
					}
					break;
			}
			if (cmp !== 0) return cmp * factor;
			// Stable tie-breakers: games desc, then san
			if (a.games !== b.games) return b.games - a.games;
			return a.san.localeCompare(b.san);
		});
	});

	const sortIndicator = (col: BookSortColumn) =>
		sortColumn() === col ? (sortDirection() === "asc" ? " ▲" : " ▼") : "";

	// --- View (mutually exclusive states, evaluated in order) ----------------
	const noticeView = () => {
		if (rebuildTask()) return null;
		const path = referencePath();
		if (!path) {
			return {
				notice: {
					kind: "info",
					title: "No reference database",
					message:
						"Pick a chess browser database as the source for the opening explorer.",
				} as NoticeView,
				actionLabel: "Open settings",
				onAction: openSettings,
			};
		}
		if (statusError()) {
			return {
				notice: {
					kind: "warning",
					title: "Reference database unavailable",
					message: statusError() ?? undefined,
				} as NoticeView,
				actionLabel: "Open settings",
				onAction: openSettings,
			};
		}
		if (status()?.state === "missing") {
			return {
				notice: {
					kind: "warning",
					title: "No position index",
					message:
						"The reference database has no position index yet. Building it once makes the explorer fast.",
				} as NoticeView,
				actionLabel: "Build index",
				onAction: () => void startBuildPositions(),
			};
		}
		if (status() && !status()!.bookStartReady) {
			return {
				notice: {
					kind: "warning",
					title: "Book cache not built",
					message:
						"This reference database predates the instant opening explorer. Build the book cache once to make the starting position load instantly.",
				} as NoticeView,
				actionLabel: "Build book cache",
				onAction: () => void startBuildBookCache(),
			};
		}
		return null;
	};

	const loadingView = () => {
		if (noticeView()) return null;
		const task = rebuildTask();
		if (task) {
			return task.progress?.message ?? "Building index…";
		}
		if (loading()) return "Loading book statistics…";
		return null;
	};

	const errorView = () =>
		loadingView() || noticeView() ? null : (fetchError() ?? null);

	const readyView = (): ReadyView | null => {
		if (errorView() || loadingView() || noticeView()) return null;
		const data = stats();
		const indexStatus = status();
		if (!data || !indexStatus) return null;
		if (data.totalGames === 0) return null;
		return {
			kind: "ready",
			stats: data,
			stale: indexStatus.state !== "ready",
			staleMessage:
				indexStatus.state === "dirty"
					? "The position index needs a rebuild; results may be out of date."
					: indexStatus.state === "stale"
						? `${formatCount(indexStatus.pending)} edited game(s) are not re-indexed yet; results may be out of date.`
						: undefined,
			staleDirty: indexStatus.state === "dirty",
		};
	};

	// "No games" is only claimed once a completed response said so — never
	// while the status probe or the first fetch for a position is in flight.
	const emptyView = () => {
		const data = stats();
		return (
			data !== null &&
			data.totalGames === 0 &&
			!noticeView() &&
			!loadingView() &&
			!errorView()
		);
	};

	return (
		<div class="book-tab">
			<Show when={referencePath()}>
				<div class="book-tab__ref-header">
					<span class="book-tab__ref-label" title={referencePath() ?? ""}>
						<span class="book-tab__ref-name" title={referencePath() ?? ""}>
							{referenceName()}
						</span>
					</span>
					<Button
						class="book-tab__ref-action"
						disabled={isStartPosition()}
						onClick={handleViewGames}
						title={
							isStartPosition()
								? "No games to show for the starting position"
								: `View games for this position in ${referenceName() ?? "reference database"}`
						}
					>
						View games
					</Button>
				</div>
			</Show>
			<Show when={gameStore.currentOpening()}>
				{(opening) => (
					<OpeningLabel opening={opening()} class="book-tab__opening" />
				)}
			</Show>
			<Show when={noticeView()} keyed>
				{(view) => (
					<div class={`book-tab__notice book-tab__notice--${view.notice.kind}`}>
						<div class="book-tab__notice-text">
							<span class="book-tab__notice-title">{view.notice.title}</span>
							<Show when={view.notice.message}>
								<span class="book-tab__notice-message">
									{view.notice.message}
								</span>
							</Show>
						</div>
						<Show when={view.actionLabel}>
							<Button
								class="book-tab__notice-action"
								onClick={() => view.onAction?.()}
							>
								{view.actionLabel}
							</Button>
						</Show>
					</div>
				)}
			</Show>
			<Show when={readyView()} keyed>
				{(view) => (
					<div class="book-tab__body">
						<Show when={view.stale}>
							<div class="book-tab__banner">
								<span class="book-tab__banner-message">
									{view.staleMessage}
								</span>
								<Button
									class="book-tab__banner-action"
									onClick={() => void startBuildPositions()}
								>
									Rebuild index
								</Button>
							</div>
						</Show>
						<div class="book-tab__list">
							<div class="book-tab__row book-tab__row--header">
								<span>Move</span>
								<For each={BOOK_SORT_COLUMNS}>
									{(col) => (
										<button
											type="button"
											class={`book-tab__header-btn${col.numeric ? " book-tab__numeric" : ""}`}
											aria-label={`Sort by ${col.label} ${sortColumn() === col.key ? sortDirection() : ""}`}
											onClick={() => handleSort(col.key)}
										>
											{col.label}
											{sortIndicator(col.key)}
										</button>
									)}
								</For>
							</div>
							<For each={sortedMoves()}>
								{(move) => (
									<BookRow
										move={move}
										total={view.stats.totalGames}
										onHoverMove={props.onHoverMove}
										onPlayMove={props.onPlayMove}
									/>
								)}
							</For>
							<div class="book-tab__row book-tab__row--totals">
								<span>Total</span>
								<span class="book-tab__games">
									{formatCount(view.stats.totalGames)}
								</span>
								<ResultMeter
									white={view.stats.whiteWins}
									draws={view.stats.draws}
									black={view.stats.blackWins}
									label="All games in this position"
								/>
								<span class="book-tab__numeric">
									{view.stats.avgRating?.toLocaleString() ?? "–"}
								</span>
								<span class="book-tab__numeric">
									{view.stats.performance?.toLocaleString() ?? "–"}
								</span>
							</div>
						</div>
					</div>
				)}
			</Show>
			<Show when={loadingView()} keyed>
				{(message) => <LoadingState label={message} />}
			</Show>
			<Show when={errorView()} keyed>
				{(message) => <EmptyState variant="padded" message={message} />}
			</Show>
			<Show when={emptyView()}>
				<EmptyState
					variant="padded"
					message="No games in the reference database for this position"
				/>
			</Show>
		</div>
	);
}

function BookRow(props: {
	move: BookMoveStats;
	total: number;
	onHoverMove: (uci: string | null) => void;
	onPlayMove: (uci: string) => void;
}) {
	const pct = () =>
		props.total > 0 ? Math.round((props.move.games / props.total) * 100) : 0;

	return (
		<button
			type="button"
			class="book-tab__row book-tab__row--move"
			title={`Play ${props.move.san} (${formatCount(props.move.games)} games)`}
			onMouseEnter={() => props.onHoverMove(props.move.uci)}
			onMouseLeave={() => props.onHoverMove(null)}
			onFocus={() => props.onHoverMove(props.move.uci)}
			onBlur={() => props.onHoverMove(null)}
			onClick={() => props.onPlayMove(props.move.uci)}
		>
			<span class="book-tab__move">{props.move.san}</span>
			<span class="book-tab__games">
				{formatCount(props.move.games)}
				<span class="book-tab__share">{pct()}%</span>
			</span>
			<ResultMeter
				white={props.move.whiteWins}
				draws={props.move.draws}
				black={props.move.blackWins}
				label={`${props.move.san} results`}
			/>
			<span class="book-tab__numeric">
				{props.move.avgRating?.toLocaleString() ?? "–"}
			</span>
			<span class="book-tab__numeric">
				{props.move.performance?.toLocaleString() ?? "–"}
			</span>
		</button>
	);
}
