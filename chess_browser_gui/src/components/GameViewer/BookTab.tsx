import { emit } from "@tauri-apps/api/event";
import { createEffect, createSignal, For, onCleanup, Show } from "solid-js";
import {
	type BookIndexStatus,
	type BookMoveStats,
	type BookPositionStats,
	bookIndexStatus,
	bookMoves,
	createMaintenanceTask,
	extractError,
} from "../../commands";
import { OPEN_SETTINGS_EVENT } from "../../fsEvents";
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
import { Button } from "../ui/Button";
import { EmptyState } from "../ui/EmptyState";
import { ResultMeter } from "../ui/ResultMeter";
import "./BookTab.css";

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

export function BookTab(props: BookTabProps) {
	const gameStore = useGameStore();
	const configStore = useConfig();
	const tasks = useTasks();

	const referencePath = () => configStore.config()?.referenceDatabase ?? null;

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

	useTauriEvent<{ path?: string }>("games-changed", (payload) => {
		const path = referencePath();
		if (path && payload?.path === path) {
			dropBookStatsForPath(path);
			void refreshStatus();
		}
	});

	// --- Actions -------------------------------------------------------------
	const openSettings = () => {
		void emit(OPEN_SETTINGS_EVENT, {}).catch((e) =>
			showError("Could not open settings", extractError(e).message),
		);
	};

	const startBuildIndexes = async () => {
		const path = referencePath();
		if (!path) return;
		try {
			await createMaintenanceTask("build-indexes", path);
		} catch (e) {
			showError("Could not build indexes", extractError(e).message);
		}
	};

	const startReindex = async () => {
		const path = referencePath();
		if (!path) return;
		try {
			await createMaintenanceTask("reindex", path);
		} catch (e) {
			showError("Could not rebuild indexes", extractError(e).message);
		}
	};

	// Rebuild detection: any active reindex/build-indexes task on the
	// reference database puts the tab in a loading state, whatever window
	// started it (the task store is hydrated globally).
	const rebuildTask = () =>
		tasks
			.tasks()
			.find(
				(task) =>
					task.targetPath === referencePath() &&
					(task.kind === "reindex" || task.kind === "build-indexes") &&
					isActiveStatus(task.status),
			);

	// --- Per-position statistics (latest-wins, cached) ----------------------
	const [stats, setStats] = createSignal<BookPositionStats | null>(null);
	const [loading, setLoading] = createSignal(false);
	const [fetchError, setFetchError] = createSignal<string | null>(null);

	createEffect(() => {
		const path = referencePath();
		const fen = gameStore.currentFen();
		const indexStatus = status();
		if (!path || !fen || !indexStatus || indexStatus.state === "missing") {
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

		let cancelled = false;
		setLoading(true);
		setFetchError(null);
		bookMoves(path, fen)
			.then((result) => {
				if (!cancelled) {
					storeBookStats(path, fen, result);
					setStats(result);
				}
			})
			.catch((e) => {
				if (!cancelled) {
					setStats(null);
					setFetchError(extractError(e).message);
				}
			})
			.finally(() => {
				if (!cancelled) setLoading(false);
			});
		onCleanup(() => {
			// Latest-wins: navigating away invalidates the in-flight response.
			cancelled = true;
		});
	});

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
				actionLabel: "Open Settings",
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
				actionLabel: "Open Settings",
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
				actionLabel: "Build indexes",
				onAction: () => void startBuildIndexes(),
			};
		}
		return null;
	};

	const loadingView = () => {
		if (noticeView()) return null;
		const task = rebuildTask();
		if (task) {
			return task.progress?.message ?? "Building indexes…";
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
									onClick={() =>
										void (view.staleDirty
											? startReindex()
											: startBuildIndexes())
									}
								>
									Rebuild indexes
								</Button>
							</div>
						</Show>
						<div class="book-tab__list">
							<div class="book-tab__row book-tab__row--header">
								<span>Move</span>
								<span>Games</span>
								<span>Results</span>
								<span class="book-tab__numeric">Avg</span>
								<span class="book-tab__numeric">Perf</span>
							</div>
							<For each={view.stats.moves}>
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
				{(message) => (
					<div class="book-tab__loading">
						<span class="spinner" />
						<span>{message}</span>
					</div>
				)}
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
