import {
	batch,
	createEffect,
	createMemo,
	createSignal,
	onCleanup,
	onMount,
	Show,
} from "solid-js";
import {
	type DrawingChangeContext,
	useAction,
	useDispatch,
} from "../../actions";
import type { ClipboardPaneKind, DbKind } from "../../commands";
import {
	cbhLoadGame,
	clipboardCopyGame,
	clipboardLoadGame,
	copyGamePgn,
	extractError,
	loadGame,
	newGameView,
	pgnLoadGame,
	treeToAnnotations,
	writeClipboardText,
} from "../../commands";
import {
	bookHoverArrowShape,
	composeOverlayShapes,
} from "../../lib/boardOverlays";
import { nagBadgeShapes } from "../../lib/nagBadges";
import {
	type PlaylistPayload,
	playlistIndexOf,
	readPlaylist,
	refreshPlaylist,
	removePlaylist,
} from "../../lib/playlist";
import { createPaneResize } from "../../lib/usePaneResize";
import { createWheelStepper } from "../../lib/wheelStepper";
import { showError, showSuccess } from "../../notify";
import { useConfig } from "../../stores/configStore";
import { createGameStore, GameStoreProvider } from "../../stores/gameStore";
import {
	createGameViewerConfigStore,
	GameViewerConfigProvider,
} from "../../stores/gameViewerConfigStore";
import { loadMovesWidth } from "../../utils";
import { openNewGameWindow, setCurrentWindowTitle } from "../../webview";
import { ConfirmDialog } from "../ui/ConfirmDialog";
import { LoadingState } from "../ui/LoadingState";
import { StatusMessage } from "../ui/StatusMessage";
import { AnalysisBanner } from "./AnalysisBanner";
import { BoardSettingsModal } from "./BoardSettingsModal";
import { BoardViewToolbar } from "./BoardViewToolbar";
import { BookTab } from "./BookTab";
import { Chessboard } from "./Chessboard";
import { ClearAnnotationsDialog } from "./ClearAnnotationsDialog";
import { ClockContextMenu } from "./ClockContextMenu";
import { Clocks } from "./Clocks";
import { EditInitialCommentDialog } from "./EditInitialCommentDialog";
import { EditMoveDialog } from "./EditMoveDialog";
import { EngineSettingsModal } from "./EngineSettingsModal";
import { EvalPane } from "./EvalPane";
import { GamesTab, type GamesTabNotice } from "./GamesTab";
import { GameToolbar } from "./GameToolbar";
import { useEvalWriter } from "./hooks/useEvalWriter";
import { useGameAnalysis } from "./hooks/useGameAnalysis";
import { useGameNavigation } from "./hooks/useGameNavigation";
import { useGamePersistence } from "./hooks/useGamePersistence";
import { useMoveEditor } from "./hooks/useMoveEditor";
import { useMoveInsertion } from "./hooks/useMoveInsertion";
import { usePasteHandling } from "./hooks/usePasteHandling";
import { usePositionSetup } from "./hooks/usePositionSetup";
import {
	useDisplayActions,
	useEnginePaneActions,
} from "./hooks/useViewerActions";
import { useViewerMenus } from "./hooks/useViewerMenus";
import { useWindowLifecycle } from "./hooks/useWindowLifecycle";
import { buildGameWindowTitle, refreshWindowTitle } from "./hooks/windowTitle";
import { InitialCommentContextMenu } from "./InitialCommentContextMenu";
import { InsertMoveDialog } from "./InsertMoveDialog";
import { MoveContextMenu } from "./MoveContextMenu";
import { MoveList } from "./MoveList";
import { MoveNavigator } from "./MoveNavigator";
import { OpeningLabel } from "./OpeningLabel";
import { PasteConflictDialog } from "./PasteConflictDialog";
import { PromotionDialog } from "./PromotionDialog";
import { SaveGameDialog } from "./SaveGameDialog";
import { SetPositionDialog } from "./SetPositionDialog";
import { SwitchGameDialog } from "./SwitchGameDialog";
import { TrainingTab } from "./TrainingTab";
import { UnsavedChangesDialog } from "./UnsavedChangesDialog";
import { VariationSelector } from "./VariationSelector";
import { createViewerSideTab, ViewerSideTabs } from "./ViewerSideTabs";
import "./GameViewer.css";

interface GameViewerProps {
	dbPath: string;
	gameId?: number;
	format?: DbKind | "clipboard";
	pane?: ClipboardPaneKind;
	mode?: "view" | "new";
	/** localStorage key of the games playlist built by the database pane. */
	playlistKey?: string;
}

export function GameViewer(props: GameViewerProps) {
	const globalConfig = useConfig();
	const gameStore = createGameStore();
	const configStore = createGameViewerConfigStore();
	const sideTab = createViewerSideTab();

	// maxHistory is not user-editable in the UI; follow config (and any
	// future patch of it) reactively.
	createEffect(() => {
		const maxHistory = globalConfig.config()?.maxHistory;
		if (maxHistory != null && maxHistory > 0) {
			gameStore.setMaxHistory(maxHistory);
		}
	});

	// Host-owned board overlays: previous-move arrow (arrow highlight mode),
	// dashed engine suggestion arrows, and NAG badges annotating the current
	// move. Independent of the drawings toggle; never persisted as PGN
	// drawing tags.
	const [hoveredBookMove, setHoveredBookMove] = createSignal<string | null>(
		null,
	);
	const overlayShapes = () => {
		const shapes = [
			...composeOverlayShapes({
				lastMove: gameStore.currentLastMove(),
				lastMoveHighlight: configStore.lastMoveHighlight(),
				engineInfo: configStore.latestEngineInfo(),
				currentFen: gameStore.currentFen(),
				showEngineArrows: configStore.showEngineArrows(),
			}),
			...(configStore.showMoveAnnotations()
				? nagBadgeShapes(gameStore.currentNode())
				: []),
		];
		// The Book tab previews its hovered row as a heavily faded arrow; the
		// signal can outlive the row (tab switch), so it only applies while
		// the Book tab is the active pane.
		if (effectiveTab() === "book") {
			const hover = bookHoverArrowShape(hoveredBookMove());
			if (hover) shapes.push(hover);
		}
		return shapes;
	};

	const [boardResetKey, setBoardResetKey] = createSignal(0);
	const bumpBoardReset = () => setBoardResetKey((key) => key + 1);
	const [localShowNavButtons, setLocalShowNavButtons] = createSignal<
		boolean | null
	>(null);
	const showNavButtons = () =>
		localShowNavButtons() ?? configStore.showNavButtons();
	const [showBoardSettings, setShowBoardSettings] = createSignal(false);
	const [showEngineSettings, setShowEngineSettings] = createSignal(false);

	/**
	 * True while no modal owns the keyboard. Assigned once after all hooks
	 * have created their dialog signals; hooks receive the stable wrapper
	 * so their `when` guards read the final implementation.
	 */
	const shortcutsAllowedRef: { current: () => boolean } = {
		current: () => true,
	};
	const shortcutsAllowed = () => shortcutsAllowedRef.current();

	// The game actually shown. Starts at the game from the URL; playlist
	// navigation swaps it in place without opening a new window.
	const [currentGameId, setCurrentGameId] = createSignal(props.gameId ?? 0);
	/**
	 * Live view of the viewer props for hooks that address the game by id:
	 * after a playlist switch, saving and pasting target the shown game
	 * instead of the one from the URL.
	 */
	const liveGameProps = {
		get dbPath() {
			return props.dbPath;
		},
		get gameId() {
			return currentGameId();
		},
		get format() {
			return props.format;
		},
		get pane() {
			return props.pane;
		},
		get mode() {
			return props.mode;
		},
	};

	const menus = useViewerMenus();
	const evalWriter = useEvalWriter(gameStore, configStore);
	/**
	 * While keyboard focus sits in the Games-tab table, arrows/J/K drive
	 * the list — move navigation stays out so one press never does both.
	 */
	const gamesTableOwnsFocus = () =>
		(document.activeElement as HTMLElement | null)?.closest(
			".games-tab__table-area",
		) != null;
	const navigation = useGameNavigation(gameStore, configStore, {
		shortcutsAllowed: () => shortcutsAllowed() && !gamesTableOwnsFocus(),
	});
	const insertion = useMoveInsertion(gameStore, configStore, {
		stopPlay: navigation.stopPlay,
		shortcutsAllowed,
		bumpBoardReset,
	});
	const persistence = useGamePersistence(liveGameProps, gameStore, evalWriter, {
		shortcutsAllowed,
	});
	const positionSetup = usePositionSetup(gameStore, {
		shortcutsAllowed,
		bumpBoardReset,
	});
	const paste = usePasteHandling(
		{
			get gameId() {
				return currentGameId();
			},
		},
		gameStore,
		{
			shortcutsAllowed,
			applyInitialPosition: positionSetup.applyInitialPosition,
		},
	);
	const lifecycle = useWindowLifecycle(gameStore);
	const analysis = useGameAnalysis(props, gameStore, configStore, {
		windowLabel: lifecycle.windowLabel,
		shortcutsAllowed,
	});
	const editor = useMoveEditor(gameStore, configStore, menus);
	useEnginePaneActions(configStore);
	useDisplayActions(configStore, {
		toggleNavButtons: () =>
			setLocalShowNavButtons((v) => !(v ?? configStore.showNavButtons())),
	});

	// Games playlist ("Games" tab): snapshot built by the database pane from
	// the active filter/sort order. Shown only when it holds more than one
	// game; owned via `playlistKey` and deleted when this window closes.
	const [playlist, setPlaylist] = createSignal<PlaylistPayload | null>(null);
	const [playlistNotice, setPlaylistNotice] =
		createSignal<GamesTabNotice | null>(null);
	const [playlistRefreshing, setPlaylistRefreshing] = createSignal(false);
	const hasPlaylist = () => (playlist()?.games.length ?? 0) > 1;
	// Pending dirty-guarded playlist switch (target game id).
	const [switchTarget, setSwitchTarget] = createSignal<number | null>(null);
	const [switchingGame, setSwitchingGame] = createSignal(false);

	shortcutsAllowedRef.current = () =>
		!(
			navigation.showVariationSelector() ||
			insertion.showInsertDialog() ||
			persistence.showSaveDialog() ||
			editor.editTarget() ||
			paste.pendingPaste() ||
			paste.pendingPastePosition() ||
			editor.showClearDialog() ||
			showEngineSettings() ||
			showBoardSettings() ||
			lifecycle.showUnsavedDialog() ||
			positionSetup.showSetPositionDialog() ||
			switchTarget() !== null
		);

	const gameId = () => currentGameId();

	const dispatch = useDispatch();
	useAction({ id: "game.new-game", run: handleNewGame });
	function handleNewGame() {
		if (props.format === "clipboard") {
			openNewGameWindow({ kind: "clipboard", pane: props.pane ?? "system" });
			return;
		}
		if (props.format === "chessbase") {
			showError(
				"Read-only database",
				"ChessBase databases are read-only — new games cannot be created here. Use New game in the clipboard or a writable database.",
			);
			return;
		}
		openNewGameWindow({
			kind: "database",
			path: props.dbPath,
			format: props.format === "pgn" ? "pgn" : "chess_browser",
		});
	}

	let contentElement: HTMLDivElement | undefined;
	const movesPane = createPaneResize({
		storageKey: "chessBrowser.movesWidthPercent",
		min: 20,
		max: 75,
		defaultPercent: 33,
		anchor: "right",
		legacyLoadPx: loadMovesWidth,
	});
	const movesWidth = movesPane.percent;
	const isResizing = movesPane.resizing;

	const showClocks = createMemo(() => {
		switch (configStore.clockPaneMode()) {
			case "never":
				return false;
			case "always":
				return true;
			case "when_available":
				return gameStore.hasClocks();
		}
	});

	// At the start of the game the header names the game's own opening;
	// elsewhere, the opening of the position reached so far.
	const headerOpening = () =>
		gameStore.currentPath().length === 0
			? gameStore.gameOpening()
			: gameStore.currentOpening();

	// A persisted "games" tab with no playlist (direct open, single-game
	// database, expired key) falls back to notation; the tab bar hides Games.
	const effectiveTab = () =>
		sideTab.tab() === "games" && !hasPlaylist() ? "notation" : sideTab.tab();

	function dismissPlaylistNotice() {
		const current = playlist();
		setPlaylistNotice(
			current
				? { variant: "info", message: describePlaylistSnapshot(current) }
				: null,
		);
	}

	onMount(async () => {
		try {
			const isPgn = props.format === "pgn";
			const isChessbase = props.format === "chessbase";
			const isClipboard = props.format === "clipboard";
			let data: Awaited<ReturnType<typeof loadGame>>;
			if (props.mode === "new") {
				data = await newGameView();
				await setCurrentWindowTitle("New game");
			} else {
				data = isClipboard
					? await clipboardLoadGame(props.pane ?? "system", gameId())
					: isPgn
						? await pgnLoadGame(props.dbPath, gameId())
						: isChessbase
							? await cbhLoadGame(props.dbPath, gameId())
							: await loadGame(props.dbPath, gameId());
				await setCurrentWindowTitle(buildGameWindowTitle(data.tags, gameId()));
			}
			gameStore.setGameData(data);
			gameStore.setSavedSnapshot(gameStore.editableGameSnapshot(data));
		} catch (e) {
			gameStore.setError(extractError(e).message);
		} finally {
			gameStore.setLoading(false);
		}
	});

	createEffect(() => {
		configStore.setGameHasEvalTags(
			gameStore.gameData()?.has_eval_tags ?? false,
		);
	});

	function hasTextSelection(): boolean {
		const selection = window.getSelection();
		return (
			selection !== null &&
			!selection.isCollapsed &&
			selection.toString().trim() !== ""
		);
	}

	async function handleCopyGame() {
		const data = gameStore.gameData();
		if (!data) return;
		let annotations: Awaited<ReturnType<typeof treeToAnnotations>>;
		try {
			annotations = await treeToAnnotations(
				data.initial_comment,
				data.initial_tags,
				data.tree,
			);
		} catch {
			// The command layer already reported the error.
			return;
		}
		const isPgn = props.format === "pgn";
		const isClipboard = props.format === "clipboard";
		const newGame = props.mode === "new" && gameStore.createdId() === null;
		let pgn: string;
		try {
			pgn = isClipboard
				? await clipboardCopyGame(props.pane ?? "system", gameId(), {
						initialFen: data.initial_fen,
						initialComment: data.initial_comment,
						initialTags: data.initial_tags,
						annotations: annotations.moves,
						tags: data.tags,
					})
				: await copyGamePgn(
						props.dbPath,
						isPgn ? "pgn" : "chess_browser",
						newGame,
						{
							initialFen: data.initial_fen,
							initialComment: data.initial_comment,
							initialTags: data.initial_tags,
							annotations: annotations.moves,
							tags: data.tags,
						},
					);
		} catch {
			return;
		}
		try {
			await writeClipboardText(pgn);
			showSuccess("Copy game", "Game copied to the clipboard as PGN.");
		} catch {
			showError("Copy game", "Could not write to the clipboard.");
		}
	}

	async function discardAndClose() {
		if (lifecycle.closingWindow()) return;
		lifecycle.setClosingWindow(true);
		await lifecycle.teardownGuardAndClose();
	}

	async function saveAndQuit() {
		if (lifecycle.closingWindow() || persistence.isSaving()) return;
		const data = gameStore.gameData();
		if (!data) return;
		lifecycle.setClosingWindow(true);
		try {
			await persistence.handleSave(data.tags);
		} catch (e) {
			lifecycle.setClosingWindow(false);
			lifecycle.setShowUnsavedDialog(false);
			showError("Save failed", extractError(e).message);
			return;
		}
		persistence.handleSaved(data.tags);
		await lifecycle.teardownGuardAndClose();
	}

	/** Loads `id` from the same source database, replacing the shown game
	 * in place (position, undo history and saved snapshot are reset). */
	async function loadGameById(id: number) {
		if (switchingGame()) return;
		setSwitchingGame(true);
		navigation.stopPlay();
		try {
			const isPgn = props.format === "pgn";
			const isChessbase = props.format === "chessbase";
			const data = isPgn
				? await pgnLoadGame(props.dbPath, id)
				: isChessbase
					? await cbhLoadGame(props.dbPath, id)
					: await loadGame(props.dbPath, id);
			// Reset the path in the same batch as the tree swap so
			// derived memos never observe the new game through the old
			// (possibly variation-deep) path.
			batch(() => {
				gameStore.setCurrentPath([]);
				gameStore.setGameData(data);
				gameStore.setSavedSnapshot(gameStore.editableGameSnapshot(data));
				gameStore.clearHistory();
			});
			setCurrentGameId(id);
			syncGameUrl(id);
			await refreshWindowTitle(data.tags, id);
		} catch (e) {
			showError("Could not open game", extractError(e).message);
		} finally {
			setSwitchingGame(false);
		}
	}

	/** Keeps `?game=` in sync so a reload reopens the shown game. */
	function syncGameUrl(id: number) {
		try {
			const url = new URL(window.location.href);
			url.searchParams.set("game", String(id));
			window.history.replaceState(null, "", url.toString());
		} catch {
			// best-effort
		}
	}

	/** Dirty-guarded playlist switch: clean games swap immediately, edited
	 * games arm the switch dialog (same Save/Discard/Cancel pattern as the
	 * window-close guard). Refused while any modal owns the keyboard. */
	function requestSwitchGame(id: number) {
		if (!shortcutsAllowed()) return;
		if (gameStore.locked()) {
			showError(
				"Analysis in progress",
				"Wait for the engine analysis to finish (or cancel it) before switching games.",
			);
			return;
		}
		if (id === currentGameId() || switchingGame()) return;
		if (playlist()?.games.find((g) => g.id === id)?.deleted) {
			showError(
				"Game deleted",
				`Game #${id} was deleted and can no longer be opened.`,
			);
			return;
		}
		if (!gameStore.isDirty()) {
			void loadGameById(id);
			return;
		}
		setSwitchTarget(id);
	}

	async function saveAndSwitch() {
		const target = switchTarget();
		if (target === null || switchingGame() || persistence.isSaving()) return;
		const data = gameStore.gameData();
		if (!data) return;
		try {
			await persistence.handleSave(data.tags);
		} catch (e) {
			setSwitchTarget(null);
			showError("Save failed", extractError(e).message);
			return;
		}
		persistence.handleSaved(data.tags);
		setSwitchTarget(null);
		await loadGameById(target);
	}

	function discardAndSwitch() {
		const target = switchTarget();
		if (target === null || switchingGame()) return;
		setSwitchTarget(null);
		void loadGameById(target);
	}

	const playlistPosition = () => {
		const games = playlist()?.games;
		if (!games) return -1;
		return playlistIndexOf(games, currentGameId());
	};
	const prevGameId = () => {
		const games = playlist()?.games;
		const at = playlistPosition();
		return games && at > 0 ? games[at - 1].id : null;
	};
	const nextGameId = () => {
		const games = playlist()?.games;
		const at = playlistPosition();
		return games && at >= 0 && at + 1 < games.length ? games[at + 1].id : null;
	};

	useAction({
		id: "game.previous",
		when: () => shortcutsAllowed() && prevGameId() !== null,
		run: () => {
			const id = prevGameId();
			if (id !== null) requestSwitchGame(id);
		},
	});
	useAction({
		id: "game.next",
		when: () => shortcutsAllowed() && nextGameId() !== null,
		run: () => {
			const id = nextGameId();
			if (id !== null) requestSwitchGame(id);
		},
	});

	function describePlaylistSnapshot(payload: PlaylistPayload): string {
		const parsed = Date.parse(payload.builtAt);
		const when = Number.isNaN(parsed)
			? payload.builtAt
			: new Date(parsed).toLocaleString();
		const count = payload.games.length;
		return `List snapshot from ${when} — ${count} ${count === 1 ? "game" : "games"}. Sorting and filtering as opened from the database.`;
	}

	/** Explicit refresh of the playlist window (refresh button only — the
	 * viewer never re-queries on its own). */
	async function handleRefreshPlaylist() {
		const current = playlist();
		if (!current || playlistRefreshing()) return;
		setPlaylistRefreshing(true);
		try {
			const rebuilt = await refreshPlaylist(
				{
					format: current.format,
					path: current.dbPath,
					filter: current.filter,
					sort: current.sort,
				},
				currentGameId(),
			);
			setPlaylist(rebuilt);
			setPlaylistNotice({
				variant: "info",
				message: describePlaylistSnapshot(rebuilt),
			});
		} catch (e) {
			setPlaylistNotice({
				variant: "danger",
				message: `Could not refresh the list: ${extractError(e).message}`,
			});
		} finally {
			setPlaylistRefreshing(false);
		}
	}

	useAction({
		id: "board.change-drawings",
		run: (ctx) => {
			if (!ctx) return;
			const change = ctx as DrawingChangeContext;
			gameStore.handleDrawingChange(
				change.shapes as Parameters<typeof gameStore.handleDrawingChange>[0],
			);
		},
	});
	useAction({
		id: "board.open-settings",
		run: () => setShowBoardSettings(true),
	});
	useAction({
		id: "engine.open-settings",
		run: () => setShowEngineSettings(true),
	});
	useAction({
		id: "game.copy",
		// With text selected (a comment, the game header), Ctrl+C keeps its
		// native meaning and copies that text instead of the whole game.
		when: () => shortcutsAllowed() && !hasTextSelection(),
		run: () => void handleCopyGame(),
	});
	useAction({ id: "game.undo", when: shortcutsAllowed, run: gameStore.undo });
	useAction({ id: "game.redo", when: shortcutsAllowed, run: gameStore.redo });
	useAction({
		id: "game.dismiss-menus",
		when: shortcutsAllowed,
		run: () => {
			menus.closeContextMenu();
			menus.closeClockMenu();
		},
		preventDefault: false,
	});

	// Trackpads send many small wheel events per swipe; step per distance
	// travelled instead of per event.
	const wheelStep = createWheelStepper();

	function handleWheel(e: WheelEvent) {
		if (!e.shiftKey) {
			const target = e.target as HTMLElement | null;
			// Native scrolling wins mid-list (notation moves and the Games
			// tab table alike); move navigation only takes over at the
			// edges. No other DataTable exists in game windows, so the
			// selector cannot misfire.
			const scroller = target?.closest(
				".move-list, .games-tab .data-table__scroll",
			);
			if (scroller) {
				const atBottom =
					scroller.scrollTop + scroller.clientHeight >=
					scroller.scrollHeight - 1;
				const atTop = scroller.scrollTop <= 1;
				if ((e.deltaY > 0 && !atBottom) || (e.deltaY < 0 && !atTop)) {
					return;
				}
			}
		}
		e.preventDefault();
		const step = wheelStep(e);
		if (step > 0) {
			const mode = configStore.mouseWheelMode();
			if (mode === "none") return;
			dispatch(mode === "mainline" ? "move.advance-mainline" : "move.advance");
		} else if (step < 0) {
			dispatch("move.back");
		}
	}

	onMount(() => {
		movesPane.installWindowHandlers(() => contentElement);
		// The playlist payload is owned by this window: drop it on close so
		// abandoned keys cannot accumulate in shared localStorage. `pagehide`
		// covers Tauri window destruction racing unmount cleanup.
		const forgetPlaylist = () => {
			if (props.playlistKey) removePlaylist(props.playlistKey);
		};
		window.addEventListener("pagehide", forgetPlaylist);
		onCleanup(() => {
			navigation.stopPlay();
			window.removeEventListener("pagehide", forgetPlaylist);
			forgetPlaylist();
		});
	});

	onMount(() => {
		const key = props.playlistKey;
		if (!key || props.format === "clipboard" || props.mode === "new") return;
		const payload = readPlaylist(key);
		if (
			!payload ||
			payload.dbPath !== props.dbPath ||
			payload.games.length === 0
		) {
			// Key unknown, expired, or for another database: the Games tab
			// stays hidden and nothing re-queries silently.
			return;
		}
		setPlaylist(payload);
		setPlaylistNotice({
			variant: "info",
			message: describePlaylistSnapshot(payload),
		});
	});

	return (
		<GameStoreProvider store={gameStore}>
			<GameViewerConfigProvider store={configStore}>
				<div
					class="game-viewer"
					classList={{
						"game-viewer--resizing": isResizing(),
						"game-viewer--locked": analysis.busy(),
					}}
				>
					<Show when={analysis.busy()}>
						<AnalysisBanner
							task={analysis.activeTask()}
							applying={analysis.applying()}
							onCancel={analysis.cancelAnalysis}
						/>
					</Show>
					<div class="game-viewer__header">
						<GameToolbar
							dispatch={dispatch}
							isSaving={persistence.isSaving()}
							isReadOnly={props.format === "chessbase"}
							isAnalyzing={analysis.busy()}
							noEngine={!configStore.selectedEngine()}
						/>
						<Show when={gameStore.gameData() && !gameStore.loading()}>
							<div
								class="game-viewer__header-tabs"
								style={{ width: `${movesWidth()}%` }}
							>
								<ViewerSideTabs
									value={effectiveTab()}
									onChange={sideTab.setTab}
									showGames={hasPlaylist()}
								/>
							</div>
						</Show>
					</div>
					<Show when={gameStore.loading()}>
						<LoadingState class="loading-state--text" label="Loading game…" />
					</Show>
					<Show when={gameStore.error()}>
						<StatusMessage variant="danger" class="game-viewer__error">
							{gameStore.error()}
						</StatusMessage>
					</Show>
					<Show when={gameStore.gameData() && !gameStore.loading()}>
						<div class="game-viewer__content" ref={contentElement}>
							<div
								class="game-viewer__board-area"
								classList={{
									"game-viewer__board-area--nav-hidden": !showNavButtons(),
								}}
								onWheel={handleWheel}
							>
								<div class="game-viewer__board-wrap">
									<Chessboard
										fen={gameStore.currentFen()}
										orientation={configStore.boardOrientation()}
										turnColor={gameStore.currentTurnColor()}
										isCheck={gameStore.currentIsCheck()}
										lastMove={gameStore.currentLastMove()}
										legalMoves={
											gameStore.locked() ? {} : gameStore.currentLegalMoves()
										}
										drawingShapes={gameStore.currentDrawingShapes()}
										showDrawingShapes={configStore.showDrawingShapes()}
										overlayShapes={overlayShapes()}
										onUserMove={(from, to) =>
											dispatch("move.user-move", { from, to })
										}
										onDrawingChange={(shapes) =>
											dispatch("board.change-drawings", { shapes })
										}
										boardResetKey={boardResetKey()}
										showDests={configStore.showDests()}
										draggable={configStore.draggable()}
										highlightLastMove={
											configStore.highlightLastMove() &&
											configStore.lastMoveHighlight() === "squares"
										}
										highlightCheck={configStore.highlightCheck()}
										showCoordinates={configStore.showCoordinates()}
										animationDuration={configStore.animationDuration()}
										inputMode={configStore.moveInput()}
										onPromotionNeeded={insertion.openPromotion}
										moveUci={gameStore.currentNode()?.uci ?? ""}
									/>
									<BoardViewToolbar
										dispatch={dispatch}
										showDrawingShapes={configStore.showDrawingShapes()}
										showNavButtons={showNavButtons()}
									/>
								</div>
								<Show when={showNavButtons()}>
									<MoveNavigator
										dispatch={dispatch}
										canGoBack={gameStore.canGoBack()}
										canGoForward={gameStore.canGoForward()}
										canGoPrevGame={prevGameId() !== null}
										canGoNextGame={nextGameId() !== null}
										isPlaying={configStore.isPlaying()}
									/>
								</Show>
							</div>
							<div
								class="game-viewer__divider"
								onMouseDown={(e) => movesPane.startResize(e, contentElement)}
							/>
							<div
								class="game-viewer__moves-area"
								style={{ width: `${movesWidth()}%` }}
								onWheel={handleWheel}
							>
								<div class="game-viewer__tab-panels">
									<Show when={effectiveTab() === "notation"}>
										<div class="game-viewer__game-info">
											<div class="game-viewer__game-info-row1">
												<span class="game-viewer__players">
													{gameStore.gameData()!.tags.white}
													<Show
														when={gameStore.gameData()!.tags.white_elo !== null}
													>
														{` (${gameStore.gameData()!.tags.white_elo})`}
													</Show>{" "}
													vs {gameStore.gameData()!.tags.black}
													<Show
														when={gameStore.gameData()!.tags.black_elo !== null}
													>
														{` (${gameStore.gameData()!.tags.black_elo})`}
													</Show>
												</span>
											</div>
											<div class="game-viewer__game-info-row2">
												{gameStore.gameData()!.tags.event}
												{gameStore.gameData()!.tags.event &&
												gameStore.gameData()!.tags.date
													? ", "
													: ""}
												{gameStore.gameData()!.tags.date}
											</div>
											<Show when={headerOpening()}>
												{(opening) => <OpeningLabel opening={opening()} />}
											</Show>
										</div>
										<Show when={gameStore.gameData()!.initial_comment}>
											<div
												class="game-viewer__initial-comment"
												onDblClick={() => dispatch("game.edit-initial-comment")}
												onContextMenu={menus.openInitialCommentMenu}
											>
												{gameStore.gameData()!.initial_comment}
											</div>
										</Show>
										<Show when={showClocks()}>
											<Clocks onContextMenu={menus.openClockMenu} />
										</Show>
										<MoveList
											onDoubleClick={(entry) => {
												dispatch("move.jump-to-ply", { path: entry.path });
												dispatch("game.edit-comment", entry);
											}}
											onContextMenu={menus.handleContextMenu}
											onDrawingContextMenu={menus.handleDrawingContextMenu}
										/>
									</Show>
									<Show when={effectiveTab() === "games" && playlist()}>
										{(list) => (
											<GamesTab
												playlist={list()}
												notice={playlistNotice()}
												refreshing={playlistRefreshing()}
												currentGameId={currentGameId()}
												inputEnabled={shortcutsAllowed}
												onActivate={requestSwitchGame}
												onRefresh={handleRefreshPlaylist}
												onDismissNotice={dismissPlaylistNotice}
											/>
										)}
									</Show>
									<Show when={effectiveTab() === "book"}>
										<BookTab
											onHoverMove={setHoveredBookMove}
											onPlayMove={(uci) => void insertion.playBookMove(uci)}
										/>
									</Show>
									<Show when={effectiveTab() === "training"}>
										<TrainingTab />
									</Show>
								</div>
								<Show when={configStore.showEnginePane()}>
									<EvalPane
										dispatch={dispatch}
										windowLabel={lifecycle.windowLabel()}
										onInfo={evalWriter.handleEngineInfo}
									/>
								</Show>
							</div>
						</div>
						<Show when={menus.clockMenu()}>
							<ClockContextMenu
								x={menus.clockMenu()!.x}
								y={menus.clockMenu()!.y}
								clocksHidden={configStore.clocksHidden()}
								clocksShowSeconds={configStore.clocksShowSeconds()}
								clocksShowFractional={configStore.clocksShowFractional()}
								onToggleHidden={() => dispatch("game.toggle-clocks-hidden")}
								onToggleSeconds={() => dispatch("game.toggle-clocks-seconds")}
								onToggleFractional={() =>
									dispatch("game.toggle-clocks-fractional")
								}
								onClose={menus.closeClockMenu}
							/>
						</Show>
						<Show when={menus.initialCommentMenu()}>
							<InitialCommentContextMenu
								x={menus.initialCommentMenu()!.x}
								y={menus.initialCommentMenu()!.y}
								onEdit={() => dispatch("game.edit-initial-comment")}
								onClose={menus.closeInitialCommentMenu}
							/>
						</Show>
						<Show
							when={
								navigation.showVariationSelector() && gameStore.currentNode()
							}
						>
							<VariationSelector
								parent={gameStore.currentNode()!}
								children={gameStore.currentNode()!.children}
								onSelect={navigation.selectVariation}
								onCancel={navigation.cancelVariationSelector}
							/>
						</Show>
						<Show
							when={
								insertion.showInsertDialog() && insertion.pendingInsertUci()
							}
						>
							<InsertMoveDialog
								uci={insertion.pendingInsertUci()!}
								canInsertVariation={
									gameStore.currentVariationDepth() <
									insertion.maxVariationDepth
								}
								onInsertAsMainline={() => dispatch("move.insert-mainline")}
								onInsertAsVariation={() => dispatch("move.insert-variation")}
								onCancel={() => dispatch("move.cancel-insert")}
							/>
						</Show>
						<Show when={insertion.showPromotionDialog()}>
							<PromotionDialog
								color={gameStore.currentTurnColor()}
								destSquare={insertion.promotionTo()!}
								onSelect={(role) => dispatch("move.promote-pawn", { role })}
								onCancel={() => dispatch("move.cancel-promotion")}
							/>
						</Show>
						<Show when={paste.pendingPaste()}>
							<PasteConflictDialog
								ply={paste.pendingPaste()!.conflict.ply}
								bufferSan={paste.pendingPaste()!.conflict.buffer_san}
								pastedSan={paste.pendingPaste()!.conflict.pasted_san}
								canInsertVariation={
									paste.pendingPaste()!.conflict.can_insert_variation
								}
								onInsertAsMainline={paste.confirmPasteAsMainline}
								onInsertAsVariation={paste.confirmPasteAsVariation}
								onCancel={paste.cancelPasteDialog}
							/>
						</Show>
						<Show when={paste.pendingPastePosition()}>
							<ConfirmDialog
								title="Set up initial position"
								message="Setting up a different initial position erases all moves and related annotations in this game."
								confirmLabel="Set position"
								danger
								onConfirm={paste.confirmPastePosition}
								onCancel={paste.cancelPastePosition}
							/>
						</Show>
						<Show when={persistence.showSaveDialog()}>
							<SaveGameDialog
								dbPath={persistence.saveDbLabel()}
								gameId={
									props.mode === "new" ? (gameStore.createdId() ?? 0) : gameId()
								}
								tags={gameStore.gameData()!.tags}
								initialFen={gameStore.gameData()!.initial_fen}
								format={props.format ?? "chess_browser"}
								isNew={props.mode === "new" && gameStore.createdId() === null}
								onSave={persistence.handleSave}
								onSaved={persistence.handleSaved}
								onCancel={persistence.closeSaveDialog}
							/>
						</Show>
						<Show when={menus.contextMenu()}>
							<MoveContextMenu
								menu={menus.contextMenu()!}
								dispatch={dispatch}
								initialCommentLabel={
									gameStore.gameData()!.initial_comment
										? "Edit initial comment…"
										: "Add initial comment…"
								}
								isFirstWhiteMove={editor.isFirstWhiteMove}
								onClose={menus.closeContextMenu}
							/>
						</Show>
						<Show when={editor.editTarget()}>
							<EditMoveDialog
								moveLabel={editor.editTarget()!.moveLabel}
								initialComment={editor.editTarget()!.comment}
								tags={editor.editTarget()!.tags}
								clockTag={editor.editTarget()!.clockTag}
								initialNags={editor.editTarget()!.nags}
								activePane={editor.editTarget()!.activePane}
								onSave={editor.saveEdit}
								onCancel={editor.cancelEdit}
							/>
						</Show>
						<Show when={editor.showInitialCommentDialog()}>
							<EditInitialCommentDialog
								initialComment={gameStore.gameData()!.initial_comment ?? ""}
								initialTags={gameStore.gameData()!.initial_tags}
								// Backend clock tags are always "clk" or "clkc"; the
								// generated type is plain string, so narrow back to
								// the dialog's contract here.
								clockTag={gameStore.gameData()!.clock_tag as "clk" | "clkc"}
								onSave={editor.saveInitialComment}
								onCancel={editor.cancelInitialCommentEditor}
							/>
						</Show>
						<Show when={editor.showClearDialog()}>
							<ClearAnnotationsDialog
								onConfirm={editor.handleClearAnnotations}
								onCancel={() => editor.setShowClearDialog(false)}
							/>
						</Show>
						<Show
							when={
								positionSetup.showSetPositionDialog() &&
								gameStore.gameData() !== null &&
								!gameStore.loading()
							}
						>
							<SetPositionDialog
								initialFen={gameStore.currentFen()}
								hasMoves={(gameStore.gameData()?.tree.children.length ?? 0) > 0}
								onConfirm={positionSetup.handleSetPosition}
								onCancel={() => positionSetup.setShowSetPositionDialog(false)}
							/>
						</Show>
						<Show when={showEngineSettings()}>
							<EngineSettingsModal
								onSave={(payload) => {
									const restartAnalysis =
										payload.selectedIndex !==
											configStore.selectedEngineIndex() ||
										payload.maxDepth !== configStore.maxDepth() ||
										payload.stopAtMaxDepth !== configStore.stopAtMaxDepth() ||
										payload.lines !== configStore.lines();
									const policyChanged =
										payload.writeEvalPolicy !== configStore.writeEvalPolicy();
									const currentInfo = configStore.latestEngineInfo();
									evalWriter.resetEvalWriteCursor();
									configStore.setSelectedEngineIndex(payload.selectedIndex);
									configStore.setMaxDepth(payload.maxDepth);
									configStore.setStopAtMaxDepth(payload.stopAtMaxDepth);
									configStore.setWriteEvalPolicy(payload.writeEvalPolicy);
									configStore.setLines(payload.lines);
									if (!restartAnalysis && policyChanged && currentInfo) {
										evalWriter.handleEngineInfo(currentInfo);
									}
								}}
								onEngineConfigSaved={(engine, index) => {
									evalWriter.resetEvalWriteCursor();
									configStore.setEnginesList((prev) => {
										const next = [...prev];
										if (index >= 0 && index < next.length) next[index] = engine;
										return next;
									});
								}}
								onClose={() => setShowEngineSettings(false)}
							/>
						</Show>
						<Show when={lifecycle.showUnsavedDialog()}>
							<UnsavedChangesDialog
								busy={lifecycle.closingWindow()}
								saving={persistence.isSaving()}
								onDiscard={discardAndClose}
								onSaveAndQuit={saveAndQuit}
								onCancel={() => lifecycle.setShowUnsavedDialog(false)}
							/>
						</Show>
						<Show
							when={switchTarget() !== null && !lifecycle.showUnsavedDialog()}
						>
							<SwitchGameDialog
								targetId={switchTarget() ?? 0}
								busy={switchingGame() || persistence.isSaving()}
								saving={persistence.isSaving()}
								onSaveAndSwitch={() => void saveAndSwitch()}
								onDiscard={discardAndSwitch}
								onCancel={() => setSwitchTarget(null)}
							/>
						</Show>
					</Show>
					<Show when={showBoardSettings()}>
						<BoardSettingsModal onClose={() => setShowBoardSettings(false)} />
					</Show>
				</div>
			</GameViewerConfigProvider>
		</GameStoreProvider>
	);
}
