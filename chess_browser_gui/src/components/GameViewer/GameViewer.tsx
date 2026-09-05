import {
	createEffect,
	createMemo,
	createSignal,
	onCleanup,
	onMount,
	Show,
} from "solid-js";
import {
	type DrawingChangeContext,
	type MovePathContext,
	type PromotionContext,
	type UserMoveContext,
	useAction,
	useDispatch,
} from "../../actions";
import {
	applyPasteGame,
	cbhLoadGame,
	clipboardCopyGame,
	clipboardCreateGame,
	clipboardLoadGame,
	clipboardSaveGame,
	copyGamePgn,
	createGame,
	extractError,
	getConfig,
	loadGame,
	newGameView,
	pgnCreateGame,
	pgnLoadGame,
	pgnSaveGame,
	positionInfo,
	readClipboardText,
	removeBoardState,
	saveGame,
	setBoardState,
	treeToAnnotations,
	validateMove,
	writeClipboardText,
} from "../../commands";
import {
	DATABASES_CHANGED_EVENT,
	type DatabasesChangedPayload,
} from "../../fsEvents";
import {
	bookHoverArrowShape,
	composeOverlayShapes,
} from "../../lib/boardOverlays";
import { looksLikeFen } from "../../lib/chess/fen";
import { useTauriEvent } from "../../lib/composables";
import {
	applyEvalPolicy,
	formatEvalTag,
	isWriteEvalPolicy,
} from "../../lib/evaluation";
import { nagBadgeShapes } from "../../lib/nagBadges";
import { formatSan } from "../../lib/sanFormat";
import { showError, showInfo, showSuccess } from "../../notify";
import {
	type ClearAnnotationsSelections,
	createGameStore,
	GameStoreProvider,
} from "../../stores/gameStore";
import {
	createGameViewerConfigStore,
	GameViewerConfigProvider,
} from "../../stores/gameViewerConfigStore";
import type {
	ClipboardPaneKind,
	CommentTag,
	DbKind,
	EngineInfo,
	GameTagsView,
	GameViewData,
	MoveEntry,
	MoveResultDto,
	PasteConflict,
	PasteMode,
	PositionInfoDto,
} from "../../types";
import {
	hashString,
	loadMovesWidth,
	loadMovesWidthPercent,
	saveMovesWidthPercent,
} from "../../utils";
import {
	destroyCurrentWindow,
	getCurrentWindowLabel,
	listenCurrentWindowCloseRequested,
	openGameWindow,
	setCurrentWindowTitle,
} from "../../webview";
import {
	ArrowUpIcon,
	ClockIcon,
	DeleteIcon,
	EditIcon,
	EraserIcon,
	EyeSlashIcon,
} from "../icons";
import { ConfirmDialog } from "../ui/ConfirmDialog";
import { ContextMenu } from "../ui/ContextMenu";
import { LoadingState } from "../ui/LoadingState";
import { StatusMessage } from "../ui/StatusMessage";
import { BoardSettingsModal } from "./BoardSettingsModal";
import { BoardViewToolbar } from "./BoardViewToolbar";
import { BookTab } from "./BookTab";
import { Chessboard } from "./Chessboard";
import { ClearAnnotationsDialog } from "./ClearAnnotationsDialog";
import { Clocks } from "./Clocks";
import { EditInitialCommentDialog } from "./EditInitialCommentDialog";
import { EditMoveDialog, type EditMovePane } from "./EditMoveDialog";
import { EngineSettingsModal } from "./EngineSettingsModal";
import { EvalPane } from "./EvalPane";
import { GameToolbar } from "./GameToolbar";
import { InsertMoveDialog } from "./InsertMoveDialog";
import { MoveList } from "./MoveList";
import { MoveNavigator } from "./MoveNavigator";
import { PasteConflictDialog } from "./PasteConflictDialog";
import { PromotionDialog } from "./PromotionDialog";
import { SaveGameDialog } from "./SaveGameDialog";
import { SetPositionDialog } from "./SetPositionDialog";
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
}

function buildGameWindowTitle(tags: GameTagsView, gameId: number): string {
	const white = tags.white.trim();
	const black = tags.black.trim();
	const event = tags.event.trim();
	const year = tags.date.match(/^(\d{4})\./)?.[1] ?? "";

	const players = white && black ? `${white} - ${black}` : white || black;
	const title =
		[players, event].filter(Boolean).join(", ") + (year ? ` (${year})` : "");
	return title || `Game #${gameId}`;
}

async function refreshWindowTitle(tags: GameTagsView, gameId: number) {
	await setCurrentWindowTitle(buildGameWindowTitle(tags, gameId));
}

export function GameViewer(props: GameViewerProps) {
	const MAX_VARIATION_DEPTH = 4;

	const gameStore = createGameStore();
	const configStore = createGameViewerConfigStore();
	const sideTab = createViewerSideTab();

	const [showVariationSelector, setShowVariationSelector] = createSignal(false);
	const [pendingForwardPath, setPendingForwardPath] = createSignal<
		number[] | null
	>(null);
	const [showInsertDialog, setShowInsertDialog] = createSignal(false);
	const [pendingInsertUci, setPendingInsertUci] = createSignal<string | null>(
		null,
	);
	const [pendingInsertResult, setPendingInsertResult] =
		createSignal<MoveResultDto | null>(null);
	const [showPromotionDialog, setShowPromotionDialog] = createSignal(false);
	const [promotionFrom, setPromotionFrom] = createSignal<string | null>(null);
	const [promotionTo, setPromotionTo] = createSignal<string | null>(null);
	const [boardResetKey, setBoardResetKey] = createSignal(0);
	const [localShowNavButtons, setLocalShowNavButtons] = createSignal<
		boolean | null
	>(null);
	const showNavButtons = () =>
		localShowNavButtons() ?? configStore.showNavButtons();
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
		if (sideTab.tab() === "book") {
			const hover = bookHoverArrowShape(hoveredBookMove());
			if (hover) shapes.push(hover);
		}
		return shapes;
	};
	const [contextMenu, setContextMenu] = createSignal<{
		x: number;
		y: number;
		entry: MoveEntry;
		drawingsOnly: boolean;
	} | null>(null);
	const [clockMenu, setClockMenu] = createSignal<{
		x: number;
		y: number;
	} | null>(null);
	const [initialCommentMenu, setInitialCommentMenu] = createSignal<{
		x: number;
		y: number;
	} | null>(null);
	const [showInitialCommentDialog, setShowInitialCommentDialog] =
		createSignal(false);
	const [showBoardSettings, setShowBoardSettings] = createSignal(false);
	const [editTarget, setEditTarget] = createSignal<{
		path: number[];
		comment: string;
		tags: CommentTag[];
		clockTag: "clk" | "clkc";
		nags: number[];
		moveLabel: string;
		activePane: EditMovePane;
	} | null>(null);
	const [showSaveDialog, setShowSaveDialog] = createSignal(false);
	const [isSaving, setIsSaving] = createSignal(false);
	const [pendingPaste, setPendingPaste] = createSignal<{
		pgn: string;
		conflict: PasteConflict;
	} | null>(null);
	/** Set while the destructive warning for a pasted FEN is shown. */
	const [pendingPastePosition, setPendingPastePosition] =
		createSignal<PositionInfoDto | null>(null);
	const [showClearDialog, setShowClearDialog] = createSignal(false);
	const [showUnsavedDialog, setShowUnsavedDialog] = createSignal(false);
	const [closingWindow, setClosingWindow] = createSignal(false);
	const [showEngineSettings, setShowEngineSettings] = createSignal(false);
	const [showSetPositionDialog, setShowSetPositionDialog] = createSignal(false);

	/**
	 * Set when the database backing this game is deleted, moved, or renamed
	 * elsewhere. Viewing and editing keep working, but persisting changes to
	 * the old source path is blocked with a clear error.
	 */
	const [sourceGone, setSourceGone] = createSignal<"deleted" | "moved" | null>(
		null,
	);
	useTauriEvent<DatabasesChangedPayload>(DATABASES_CHANGED_EVENT, (payload) => {
		if (props.format === "clipboard") return;
		if (payload.deletedPaths.includes(props.dbPath)) {
			setSourceGone("deleted");
			return;
		}
		if (payload.renamedPaths.some((entry) => entry.from === props.dbPath)) {
			setSourceGone("moved");
		}
	});

	const gameId = () => props.gameId ?? 0;
	const handleNewGame = () => {
		const timestamp = Date.now();
		if (props.format === "clipboard") {
			const pane = props.pane ?? "system";
			openGameWindow(
				`game-new-clipboard-${pane}-${timestamp}`,
				`/index.html?format=clipboard&pane=${pane}&new=1`,
				"New game",
			);
			return;
		}
		if (props.format === "chessbase") {
			showError(
				"Read-only database",
				"ChessBase databases are read-only — new games cannot be created here. Use New game in the clipboard or a writable database.",
			);
			return;
		}
		const format = props.format === "pgn" ? "&format=pgn" : "";
		openGameWindow(
			`game-new-${hashString(props.dbPath)}-${timestamp}`,
			`/index.html?db=${encodeURIComponent(props.dbPath)}&new=1${format}`,
			"New game",
		);
	};
	useAction({ id: "game.new-game", run: handleNewGame });
	let contentElement: HTMLDivElement | undefined;
	const savedMovesWidthPercent = loadMovesWidthPercent();
	const savedMovesWidthPixels = loadMovesWidth();
	const initialMovesWidth =
		savedMovesWidthPercent ??
		(savedMovesWidthPixels == null
			? 33
			: (savedMovesWidthPixels / window.innerWidth) * 100);
	const [movesWidth, setMovesWidth] = createSignal(
		Math.max(20, Math.min(75, initialMovesWidth)),
	);
	const [isResizing, setIsResizing] = createSignal(false);

	let playTimer: ReturnType<typeof setInterval> | null = null;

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

	const saveDbLabel = () =>
		props.format === "clipboard"
			? `Clipboard (${props.pane === "app" ? "App clipboard" : "System clipboard"})`
			: props.dbPath;

	const [windowLabel, setWindowLabel] = createSignal<string | null>(null);

	onMount(async () => {
		setWindowLabel(await getCurrentWindowLabel());

		try {
			const config = await getConfig();
			if (config.maxHistory != null && config.maxHistory > 0) {
				gameStore.setMaxHistory(config.maxHistory);
			}
		} catch {
			// use default
		}

		try {
			const isPgn = props.format === "pgn";
			const isChessbase = props.format === "chessbase";
			const isClipboard = props.format === "clipboard";
			let data: GameViewData;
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
		const label = windowLabel();
		const fen = gameStore.currentFen();
		if (label && fen) {
			setBoardState(label, document.title, fen);
		}
	});

	createEffect(() => {
		configStore.setGameHasEvalTags(
			gameStore.gameData()?.has_eval_tags ?? false,
		);
	});

	let evalWritePositionKey: string | null = null;
	let lastEvalDepth = 0;
	let evalHistoryKey: string | null = null;
	let suppressAutoEvalWrites = false;
	let allowWindowClose = false;
	let unlistenClose: (() => void) | undefined;
	let closeListenerDisposed = false;

	const installCloseListener = () => {
		void listenCurrentWindowCloseRequested((event) => {
			if (allowWindowClose || !gameStore.isDirty()) return;
			event.preventDefault();
			if (!showUnsavedDialog()) setShowUnsavedDialog(true);
		})
			.then((dispose) => {
				if (closeListenerDisposed) {
					dispose();
				} else {
					unlistenClose = dispose;
				}
			})
			.catch(() => {});
	};

	const resetEvalWriteCursor = () => {
		evalWritePositionKey = null;
		lastEvalDepth = 0;
		evalHistoryKey = null;
	};

	createEffect(() => {
		const positionKey = `${gameStore.currentPath().join("/")}|${gameStore.currentFen()}`;
		if (positionKey === evalWritePositionKey) return;
		resetEvalWriteCursor();
		evalWritePositionKey = positionKey;
		configStore.setLatestEngineInfo(null);
	});

	function handleEngineInfo(info: EngineInfo | null) {
		configStore.setLatestEngineInfo(info);
		if (!info) return;
		if (!info.fen || info.fen !== gameStore.currentFen()) return;

		const positionKey = `${gameStore.currentPath().join("/")}|${info.fen}`;
		if (positionKey !== evalWritePositionKey) {
			resetEvalWriteCursor();
			evalWritePositionKey = positionKey;
		}
		if (!info.maxDepthReached) {
			lastEvalDepth = 0;
			evalHistoryKey = null;
			return;
		}

		const depth = Math.max(1, info.depth);
		if (depth <= lastEvalDepth) return;
		const policy = configStore.writeEvalPolicy();
		if (!isWriteEvalPolicy(policy)) return;
		const value = formatEvalTag(info.lines[0], depth);
		if (value == null) return;

		const data = gameStore.gameData();
		if (!data || suppressAutoEvalWrites) return;
		lastEvalDepth = depth;
		const path = gameStore.currentPath();
		const currentTags =
			path.length === 0
				? data.initial_tags
				: gameStore.getNodeAt(data.tree, path).tags;
		const result = applyEvalPolicy(
			currentTags,
			value,
			depth,
			Math.max(1, configStore.maxDepth()),
			policy,
		);
		if (!result.changed) return;

		if (evalHistoryKey !== positionKey) {
			gameStore.pushHistory();
			evalHistoryKey = positionKey;
		}
		gameStore.setGameData((prev) => {
			if (!prev) return prev;
			const next = structuredClone(prev);
			if (path.length === 0) {
				next.initial_tags = result.tags;
			} else {
				gameStore.getNodeAt(next.tree, path).tags = result.tags;
			}
			return next;
		});
	}

	function stopPlay() {
		if (playTimer !== null) {
			clearInterval(playTimer);
			playTimer = null;
		}
		configStore.setIsPlaying(false);
	}

	function togglePlay() {
		if (configStore.isPlaying()) {
			stopPlay();
		} else {
			const node = gameStore.currentNode();
			if (!node || node.children.length === 0) return;
			configStore.setIsPlaying(true);
			playTimer = setInterval(() => {
				const n = gameStore.currentNode();
				if (!n || n.children.length === 0) {
					stopPlay();
					return;
				}
				gameStore.setCurrentPath((prev) => [...prev, 0]);
			}, configStore.autoplayIntervalMs());
		}
	}

	function goForward(mainlineOnly: boolean = false) {
		stopPlay();
		const node = gameStore.currentNode();
		if (!node || node.children.length === 0) return;

		if (!mainlineOnly && node.children.length > 1) {
			setPendingForwardPath(gameStore.currentPath());
			setShowVariationSelector(true);
			return;
		}

		gameStore.setCurrentPath((prev) => [...prev, 0]);
	}

	function goBackward() {
		stopPlay();
		const path = gameStore.currentPath();
		if (path.length === 0) return;
		gameStore.setCurrentPath(path.slice(0, -1));
	}

	function goToStart() {
		stopPlay();
		gameStore.setCurrentPath([]);
	}

	function goToEnd() {
		stopPlay();
		const data = gameStore.gameData();
		if (!data) return;

		const path: number[] = [];
		let node = data.tree;
		while (node.children.length > 0) {
			path.push(0);
			node = node.children[0];
		}
		gameStore.setCurrentPath(path);
	}

	function jumpToPly(path?: number[]) {
		if (path !== undefined) {
			stopPlay();
			gameStore.setCurrentPath(path);
		}
	}

	async function selectVariation(childIndex: number) {
		setShowVariationSelector(false);
		const branchPath = pendingForwardPath();
		if (branchPath === null) return;

		stopPlay();
		gameStore.setCurrentPath([...branchPath, childIndex]);
		setPendingForwardPath(null);
	}

	function cancelVariationSelector() {
		setShowVariationSelector(false);
		setPendingForwardPath(null);
	}

	async function handleUserMove(from: string, to: string, promotion?: string) {
		stopPlay();
		const data = gameStore.gameData();
		if (!data) return;

		const uci = from + to + (promotion ?? "");
		const path = gameStore.currentPath();
		const node = gameStore.getNodeAt(data.tree, path);

		for (let i = 0; i < node.children.length; i++) {
			if (node.children[i].uci === uci) {
				gameStore.setCurrentPath([...path, i]);
				return;
			}
		}

		try {
			const result = await validateMove(node.fen, uci);

			if (node.children.length === 0) {
				gameStore.insertMoveAsMainline(uci, result);
			} else {
				setPendingInsertUci(uci);
				setPendingInsertResult(result);
				setShowInsertDialog(true);
			}
		} catch {
			return;
		}
	}

	function handlePromotionSelect(role: "queen" | "rook" | "bishop" | "knight") {
		setShowPromotionDialog(false);
		const from = promotionFrom();
		const to = promotionTo();
		setPromotionFrom(null);
		setPromotionTo(null);
		if (!from || !to) return;
		const suffix =
			role === "queen"
				? "q"
				: role === "rook"
					? "r"
					: role === "bishop"
						? "b"
						: "n";
		void handleUserMove(from, to, suffix);
	}

	function handlePromotionCancel() {
		setShowPromotionDialog(false);
		setPromotionFrom(null);
		setPromotionTo(null);
		setBoardResetKey((k) => k + 1);
	}

	function confirmInsertAsMainline() {
		const uci = pendingInsertUci();
		const result = pendingInsertResult();
		if (!uci || !result) return;
		gameStore.insertMoveAsMainline(uci, result);
		setShowInsertDialog(false);
		setPendingInsertUci(null);
		setPendingInsertResult(null);
	}

	function confirmInsertAsVariation() {
		const uci = pendingInsertUci();
		const result = pendingInsertResult();
		if (!uci || !result) return;
		gameStore.insertMoveAsVariation(uci, result);
		setShowInsertDialog(false);
		setPendingInsertUci(null);
		setPendingInsertResult(null);
	}

	function cancelInsertDialog() {
		setShowInsertDialog(false);
		setPendingInsertUci(null);
		setPendingInsertResult(null);
		setBoardResetKey((k) => k + 1);
	}

	/**
	 * Plays a move picked from the Book tab: advancing to an existing child
	 * wins, a leaf extends the main line, anything else inserts the move as
	 * a new variation (no prompt — the user explicitly chose the move).
	 */
	async function playBookMove(uci: string) {
		const data = gameStore.gameData();
		if (!data) return;
		const path = gameStore.currentPath();
		const node = gameStore.getNodeAt(data.tree, path);

		for (let i = 0; i < node.children.length; i++) {
			if (node.children[i].uci === uci) {
				stopPlay();
				gameStore.setCurrentPath([...path, i]);
				return;
			}
		}

		try {
			const result = await validateMove(node.fen, uci);
			stopPlay();
			if (node.children.length === 0) {
				gameStore.insertMoveAsMainline(uci, result);
			} else if (gameStore.currentVariationDepth() < MAX_VARIATION_DEPTH) {
				gameStore.insertMoveAsVariation(uci, result);
			} else {
				showError(
					"Cannot insert variation",
					`Variations are limited to ${MAX_VARIATION_DEPTH} levels of nesting`,
				);
			}
		} catch {
			return;
		}
	}

	type EngineMoveInsertMode = "prompt" | "mainline" | "variation";

	async function insertEngineMove(mode: EngineMoveInsertMode) {
		if (!shortcutsAllowed()) return;
		const info = configStore.latestEngineInfo();
		if (
			!configStore.selectedEngine() ||
			!info ||
			info.status === "stopped" ||
			info.fen !== gameStore.currentFen()
		) {
			return;
		}

		const uci = info.lines[0]?.uciPv[0];
		if (!uci) return;

		const node = gameStore.currentNode();
		if (!node) return;
		stopPlay();
		const existingIndex = node.children.findIndex((child) => child.uci === uci);
		if (existingIndex >= 0) {
			gameStore.setCurrentPath([...gameStore.currentPath(), existingIndex]);
			return;
		}

		try {
			const result = await validateMove(node.fen, uci);
			if (mode === "prompt") {
				if (node.children.length === 0) {
					gameStore.insertMoveAsMainline(uci, result);
				} else {
					setPendingInsertUci(uci);
					setPendingInsertResult(result);
					setShowInsertDialog(true);
				}
			} else if (mode === "mainline") {
				gameStore.insertMoveAsMainline(uci, result);
			} else if (gameStore.currentVariationDepth() < MAX_VARIATION_DEPTH) {
				gameStore.insertMoveAsVariation(uci, result);
			}
		} catch {
			return;
		}
	}

	function handleContextMenu(e: MouseEvent, entry: MoveEntry) {
		e.preventDefault();
		setContextMenu({ x: e.clientX, y: e.clientY, entry, drawingsOnly: false });
	}

	function handleDrawingContextMenu(e: MouseEvent, entry: MoveEntry) {
		e.preventDefault();
		setContextMenu({ x: e.clientX, y: e.clientY, entry, drawingsOnly: true });
	}

	function closeContextMenu() {
		setContextMenu(null);
	}

	function closeClockMenu() {
		setClockMenu(null);
	}

	function formatMoveLabel(entry: MoveEntry): string {
		return `${entry.move_number}${entry.is_white ? "." : "..."}${formatSan(entry.san, configStore.notationStyle())}`;
	}

	function openMoveEditor(entry: MoveEntry, activePane: EditMovePane) {
		const data = gameStore.gameData();
		if (!data) return;
		const node = gameStore.getNodeAt(data.tree, entry.path);
		setEditTarget({
			path: entry.path,
			comment: node.comment ?? "",
			tags: node.tags,
			clockTag: data.clock_tag,
			nags: node.nags,
			moveLabel: formatMoveLabel(entry),
			activePane,
		});
		closeContextMenu();
	}

	function saveEdit(result: {
		comment: string | null;
		tags: CommentTag[];
		nags: number[];
	}) {
		const target = editTarget();
		if (!target) return;
		gameStore.saveEdit(target.path, result);
		setEditTarget(null);
	}

	function cancelEdit() {
		setEditTarget(null);
	}

	function isFirstWhiteMove(entry: MoveEntry): boolean {
		return entry.ply === 1 && entry.is_white && !entry.is_variation;
	}

	function openInitialCommentEditor() {
		setInitialCommentMenu(null);
		setShowInitialCommentDialog(true);
	}

	function saveInitialComment(result: {
		comment: string | null;
		tags: CommentTag[];
	}) {
		gameStore.editInitialComment(result.comment, result.tags);
		setShowInitialCommentDialog(false);
	}

	function cancelInitialCommentEditor() {
		setShowInitialCommentDialog(false);
	}

	function openInitialCommentMenu(e: MouseEvent) {
		e.preventDefault();
		setInitialCommentMenu({ x: e.clientX, y: e.clientY });
	}

	function closeInitialCommentMenu() {
		setInitialCommentMenu(null);
	}

	function handleClearAnnotations(selections: ClearAnnotationsSelections) {
		const { comments } = selections;
		if (
			!selections.nags &&
			!selections.variations &&
			!comments.prose &&
			!comments.clocks &&
			!comments.drawings &&
			!comments.eval &&
			!comments.unknownTags &&
			!comments.initialComments
		) {
			setShowClearDialog(false);
			return;
		}
		gameStore.handleClearAnnotations(selections);
		setShowClearDialog(false);
	}

	function openSaveDialog() {
		suppressAutoEvalWrites = true;
		setShowSaveDialog(true);
	}

	function closeSaveDialog() {
		suppressAutoEvalWrites = false;
		setShowSaveDialog(false);
		const info = configStore.latestEngineInfo();
		if (info) handleEngineInfo(info);
	}

	function isPersistedGame() {
		return props.mode !== "new" || gameStore.createdId() !== null;
	}

	async function persistGame(tags: GameTagsView): Promise<void> {
		const data = gameStore.gameData();
		if (!data) return;
		const gone = sourceGone();
		if (gone && props.format !== "clipboard") {
			throw {
				code: "source_gone",
				message:
					gone === "deleted"
						? "The database containing this game was deleted."
						: "The database containing this game was moved or renamed.",
			};
		}
		const isPgn = props.format === "pgn";
		const isChessbase = props.format === "chessbase";
		if (isChessbase) {
			showError(
				"Read-only database",
				"ChessBase databases are read-only — changes cannot be saved. Copy the game to a writable database or the clipboard to edit it.",
			);
			throw { code: "read_only", message: "ChessBase databases are read-only" };
		}
		const isClipboard = props.format === "clipboard";
		const annotations = await treeToAnnotations(
			data.initial_comment,
			data.initial_tags,
			data.tree,
		);
		const existingId = gameStore.createdId();
		if (props.mode === "new" && existingId === null) {
			const id = isClipboard
				? await clipboardCreateGame(
						props.pane ?? "system",
						data.initial_fen,
						data.initial_comment,
						data.initial_tags,
						annotations.moves,
						tags,
					)
				: isPgn
					? await pgnCreateGame(
							props.dbPath,
							data.initial_fen,
							data.initial_comment,
							data.initial_tags,
							annotations.moves,
							tags,
						)
					: await createGame(
							props.dbPath,
							data.initial_fen,
							data.initial_comment,
							data.initial_tags,
							annotations.moves,
							tags,
						);
			gameStore.setCreatedId(id);
		} else {
			const id = existingId ?? gameId();
			if (isClipboard) {
				const result = await clipboardSaveGame(
					props.pane ?? "system",
					id,
					data.initial_fen,
					data.initial_comment,
					data.initial_tags,
					annotations.moves,
					tags,
				);
				if (result.writeBackFailed) {
					showError(
						"Saved to app clipboard",
						"The system clipboard could not be rewritten, so the game was preserved in the app clipboard.",
					);
				}
			} else {
				const save = isPgn ? pgnSaveGame : saveGame;
				await save(
					props.dbPath,
					id,
					data.initial_fen,
					data.initial_comment,
					data.initial_tags,
					annotations.moves,
					tags,
				);
			}
		}
	}

	async function handleSave(tags: GameTagsView): Promise<void> {
		if (isSaving()) return;
		setIsSaving(true);
		try {
			await persistGame(tags);
		} finally {
			setIsSaving(false);
		}
	}

	function handleSaved(tags: GameTagsView) {
		const id = gameStore.createdId() ?? gameId();
		const current = gameStore.gameData();
		if (!current) return;
		gameStore.pushHistory();
		const saved = { ...current, tags };
		gameStore.setGameData(saved);
		gameStore.setSavedSnapshot(gameStore.editableGameSnapshot(saved));
		void refreshWindowTitle(tags, id);
		showSuccess("Game saved", `Game #${id} saved successfully.`);
	}

	async function handleDirectSave() {
		if (isSaving()) return;
		const data = gameStore.gameData();
		if (!data) return;
		try {
			await handleSave(data.tags);
			handleSaved(data.tags);
		} catch (e) {
			showError("Save failed", extractError(e).message);
		}
	}

	function handleToolbarSave() {
		if (isPersistedGame()) {
			void handleDirectSave();
		} else {
			openSaveDialog();
		}
	}

	/** "Set up position": replaces the game's starting position and erases
	 * all moves. Undo restores the previous state (full GameViewData
	 * snapshot). */
	function handleSetPosition(info: PositionInfoDto) {
		if (!gameStore.gameData()) return;
		setShowSetPositionDialog(false);
		applyInitialPosition(info);
	}

	/** Applies a validated position as the game's starting position,
	 * erasing all moves. Shared by the "Set up position" dialog and
	 * pasting a FEN. */
	function applyInitialPosition(info: PositionInfoDto) {
		const data = gameStore.gameData();
		if (!data) return;
		if (info.fen === data.initial_fen && data.tree.children.length === 0) {
			// Nothing would change (same position, no moves to erase).
			return;
		}
		gameStore.setInitialPosition(info.fen, info);
		setBoardResetKey((key) => key + 1);
	}

	async function discardAndClose() {
		if (closingWindow()) return;
		setClosingWindow(true);
		allowWindowClose = true;
		unlistenClose?.();
		unlistenClose = undefined;
		setShowUnsavedDialog(false);
		try {
			await destroyCurrentWindow();
		} catch (error) {
			allowWindowClose = false;
			setClosingWindow(false);
			setShowUnsavedDialog(true);
			installCloseListener();
			showError("Failed to close window", extractError(error).message);
		}
	}

	async function saveAndQuit() {
		if (closingWindow() || isSaving()) return;
		const data = gameStore.gameData();
		if (!data) return;
		setClosingWindow(true);
		try {
			await handleSave(data.tags);
		} catch (e) {
			setClosingWindow(false);
			setShowUnsavedDialog(false);
			showError("Save failed", extractError(e).message);
			return;
		}
		handleSaved(data.tags);
		allowWindowClose = true;
		unlistenClose?.();
		unlistenClose = undefined;
		setShowUnsavedDialog(false);
		try {
			await destroyCurrentWindow();
		} catch (e) {
			allowWindowClose = false;
			setClosingWindow(false);
			setShowUnsavedDialog(true);
			installCloseListener();
			showError("Failed to close window", extractError(e).message);
		}
	}

	async function handleCopyGame() {
		const data = gameStore.gameData();
		if (!data) return;
		const annotations = await treeToAnnotations(
			data.initial_comment,
			data.initial_tags,
			data.tree,
		);
		const isPgn = props.format === "pgn";
		const isClipboard = props.format === "clipboard";
		const newGame = props.mode === "new" && gameStore.createdId() === null;
		let pgn: string;
		try {
			pgn = isClipboard
				? await clipboardCopyGame(props.pane ?? "system", gameId(), {
						gameId: gameId(),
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
							gameId: gameId(),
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

	async function handlePasteGame() {
		const data = gameStore.gameData();
		if (!data) return;
		let pgn: string;
		try {
			pgn = await readClipboardText();
		} catch {
			return;
		}
		const trimmed = pgn.trim();
		if (!trimmed) {
			showInfo("Paste game", "The clipboard is empty.");
			return;
		}
		if (looksLikeFen(trimmed)) {
			await handlePastePosition(trimmed);
			return;
		}
		await applyPaste(trimmed, "auto");
	}

	/** Pasted FEN: same effect as confirming the "Set up position" dialog
	 * with this FEN. Undo restores the previous state. */
	async function handlePastePosition(fen: string) {
		const data = gameStore.gameData();
		if (!data) return;
		let info: PositionInfoDto;
		try {
			// Validates the FEN (shakmaty rejects illegal positions) and
			// provides the tree-root data for applying it.
			info = await positionInfo(fen);
		} catch (e) {
			showError("Paste position", extractError(e).message);
			return;
		}
		if (data.tree.children.length > 0) {
			// Destructive: the game has moves that a new starting position
			// would erase; ask before applying (same warning as the
			// "Set up position" dialog).
			setPendingPastePosition(info);
			return;
		}
		applyInitialPosition(info);
	}

	function confirmPastePosition() {
		const info = pendingPastePosition();
		if (!info) return;
		setPendingPastePosition(null);
		applyInitialPosition(info);
	}

	function cancelPastePosition() {
		setPendingPastePosition(null);
	}

	async function applyPaste(pgn: string, mode: PasteMode): Promise<void> {
		const data = gameStore.gameData();
		if (!data) return;
		const annotations = await treeToAnnotations(
			data.initial_comment,
			data.initial_tags,
			data.tree,
		);
		let outcome: Awaited<ReturnType<typeof applyPasteGame>>;
		try {
			outcome = await applyPasteGame({
				gameId: gameId(),
				initialFen: data.initial_fen,
				initialComment: data.initial_comment,
				initialTags: data.initial_tags,
				annotations: annotations.moves,
				tags: data.tags,
				pgn,
				mode,
			});
		} catch {
			return;
		}

		if (outcome.kind === "applied") {
			gameStore.pushHistory();
			gameStore.setGameData(structuredClone(outcome.data));
			gameStore.setCurrentPath([]);
			void refreshWindowTitle(outcome.data.tags, outcome.data.game_id);
			showSuccess("Paste game", "Pasted game applied.");
			return;
		}

		setPendingPaste({ pgn, conflict: outcome });
	}

	async function confirmPasteAsMainline() {
		const pending = pendingPaste();
		if (!pending) return;
		setPendingPaste(null);
		await applyPaste(pending.pgn, "mainline");
	}

	async function confirmPasteAsVariation() {
		const pending = pendingPaste();
		if (!pending) return;
		setPendingPaste(null);
		await applyPaste(pending.pgn, "variation");
	}

	function cancelPasteDialog() {
		setPendingPaste(null);
	}

	function startResize(e: MouseEvent) {
		e.preventDefault();
		setIsResizing(true);
	}

	function handleMouseMove(e: MouseEvent) {
		if (!isResizing() || !contentElement) return;
		const bounds = contentElement.getBoundingClientRect();
		const newWidth = ((bounds.right - e.clientX) / bounds.width) * 100;
		setMovesWidth(Math.max(20, Math.min(75, newWidth)));
	}

	function endResize() {
		setIsResizing(false);
		saveMovesWidthPercent(movesWidth());
	}

	const shortcutsAllowed = () =>
		!(
			showVariationSelector() ||
			showInsertDialog() ||
			showSaveDialog() ||
			editTarget() ||
			pendingPaste() ||
			pendingPastePosition() ||
			showClearDialog() ||
			showEngineSettings() ||
			showBoardSettings() ||
			showUnsavedDialog() ||
			showSetPositionDialog()
		);

	function handleWheel(e: WheelEvent) {
		if (!e.shiftKey) {
			const target = e.target as HTMLElement | null;
			const scroller = target?.closest(".move-list");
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
		if (e.deltaY > 0) {
			const mode = configStore.mouseWheelMode();
			if (mode === "none") return;
			dispatch(mode === "mainline" ? "move.advance-mainline" : "move.advance");
		} else if (e.deltaY < 0) {
			dispatch("move.back");
		}
	}

	const dispatch = useDispatch();
	useAction({
		id: "move.user-move",
		run: (ctx) => {
			if (!ctx) return;
			const move = ctx as UserMoveContext;
			void handleUserMove(move.from, move.to, move.promotion);
		},
	});
	useAction({
		id: "move.insert",
		run: (ctx) => {
			if (!ctx) return;
			const move = ctx as UserMoveContext;
			void handleUserMove(move.from, move.to, move.promotion);
		},
	});
	useAction({
		id: "move.insert-engine-move",
		run: () => void insertEngineMove("prompt"),
	});
	useAction({
		id: "move.promote-pawn",
		run: (ctx) => {
			if (!ctx) return;
			const promotion = ctx as PromotionContext;
			handlePromotionSelect(promotion.role);
		},
	});
	useAction({ id: "move.cancel-promotion", run: handlePromotionCancel });
	useAction({ id: "move.cancel-insert", run: cancelInsertDialog });
	useAction({
		id: "move.jump-to-ply",
		run: (ctx) => {
			if (!ctx) return;
			const move = ctx as MovePathContext;
			jumpToPly(move.path);
		},
	});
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
		id: "engine.open-pane",
		run: () => configStore.setEnginePaneOpen(true),
	});
	useAction({
		id: "engine.close-pane",
		run: () => {
			configStore.setEngineRequestedEnabled(false);
			configStore.setLatestEngineInfo(null);
			configStore.setEnginePaneOpen(false);
		},
	});
	useAction({
		id: "engine.toggle-pane",
		run: () => {
			if (configStore.showEnginePane()) {
				configStore.setEngineRequestedEnabled(false);
				configStore.setLatestEngineInfo(null);
				configStore.setEnginePaneOpen(false);
			} else {
				configStore.setEnginePaneOpen(true);
			}
		},
	});
	useAction({
		id: "engine.enable",
		run: () => {
			configStore.setEnginePaneOpen(true);
			configStore.setEngineRequestedEnabled(true);
		},
	});
	useAction({
		id: "engine.disable",
		run: () => configStore.setEngineRequestedEnabled(false),
	});
	const adjustEngineLines = (delta: number) => {
		if (!configStore.engineRequestedEnabled()) return;
		const info = configStore.latestEngineInfo();
		if (!info || info.status === "stopped" || !info.supportsMultiPv) return;
		configStore.setLines((lines) => Math.max(1, Math.min(12, lines + delta)));
	};
	useAction({ id: "engine.increase-lines", run: () => adjustEngineLines(1) });
	useAction({ id: "engine.decrease-lines", run: () => adjustEngineLines(-1) });
	useAction({
		id: "engine.toggle",
		run: (ctx) => {
			const requested = (ctx as { enabled?: boolean } | undefined)?.enabled;
			const enabled = requested ?? !configStore.engineRequestedEnabled();
			if (enabled) {
				configStore.setEnginePaneOpen(true);
				configStore.setEngineRequestedEnabled(true);
			} else {
				configStore.setEngineRequestedEnabled(false);
			}
		},
	});
	useAction({
		id: "game.save",
		when: () => shortcutsAllowed() && !!gameStore.gameData() && !isSaving(),
		run: handleToolbarSave,
	});
	useAction({
		id: "game.copy",
		when: shortcutsAllowed,
		run: () => void handleCopyGame(),
	});
	useAction({
		id: "game.paste",
		when: shortcutsAllowed,
		run: () => void handlePasteGame(),
	});
	useAction({ id: "game.undo", when: shortcutsAllowed, run: gameStore.undo });
	useAction({ id: "game.redo", when: shortcutsAllowed, run: gameStore.redo });
	useAction({ id: "game.play-pause", run: togglePlay });
	useAction({ id: "game.edit-metadata", run: openSaveDialog });
	useAction({
		id: "game.set-position",
		when: () => shortcutsAllowed() && !!gameStore.gameData(),
		run: () => setShowSetPositionDialog(true),
	});
	useAction({
		id: "game.clear-annotations",
		run: () => setShowClearDialog(true),
	});
	useAction({
		id: "move.advance",
		when: shortcutsAllowed,
		run: () => goForward(false),
	});
	useAction({
		id: "move.advance-mainline",
		when: shortcutsAllowed,
		run: () => goForward(true),
	});
	useAction({ id: "move.back", when: shortcutsAllowed, run: goBackward });
	useAction({ id: "move.first", when: shortcutsAllowed, run: goToStart });
	useAction({ id: "move.last", when: shortcutsAllowed, run: goToEnd });
	useAction({ id: "move.insert-mainline", run: confirmInsertAsMainline });
	useAction({ id: "move.insert-variation", run: confirmInsertAsVariation });
	useAction({
		id: "move.insert-engine-move-mainline",
		run: () => void insertEngineMove("mainline"),
	});
	useAction({
		id: "move.insert-engine-move-variation",
		run: () => void insertEngineMove("variation"),
	});
	useAction({
		id: "game.dismiss-menus",
		when: shortcutsAllowed,
		run: () => {
			closeContextMenu();
			closeClockMenu();
		},
		preventDefault: false,
	});
	useAction({
		id: "game.edit-comment",
		run: (ctx) => {
			const entry = (ctx as MoveEntry | undefined) ?? contextMenu()?.entry;
			if (entry) openMoveEditor(entry, "comment");
		},
	});
	useAction({
		id: "game.edit-initial-comment",
		run: () => openInitialCommentEditor(),
	});
	useAction({
		id: "game.edit-annotations",
		run: (ctx) => {
			const entry = (ctx as MoveEntry | undefined) ?? contextMenu()?.entry;
			if (entry) openMoveEditor(entry, "annotations");
		},
	});
	useAction({
		id: "game.remove-comment",
		run: (ctx) => {
			const entry = (ctx as MoveEntry | undefined) ?? contextMenu()?.entry;
			if (!entry || entry.comment == null) return;
			gameStore.removeComment(entry.path);
			closeContextMenu();
		},
	});
	useAction({
		id: "game.remove-drawings",
		run: (ctx) => {
			const entry = (ctx as MoveEntry | undefined) ?? contextMenu()?.entry;
			if (!entry) return;
			gameStore.removeDrawings(entry.path);
			closeContextMenu();
		},
	});
	useAction({
		id: "game.delete-variation",
		run: (ctx) => {
			const entry = (ctx as MoveEntry | undefined) ?? contextMenu()?.entry;
			if (!entry) return;
			gameStore.deleteVariation(entry.path);
			closeContextMenu();
		},
	});
	useAction({
		id: "game.promote-variation",
		run: (ctx) => {
			const entry = (ctx as MoveEntry | undefined) ?? contextMenu()?.entry;
			if (!entry) return;
			gameStore.promoteVariation(entry.path);
			closeContextMenu();
		},
	});
	useAction({
		id: "game.delete-from-here",
		run: (ctx) => {
			const entry = (ctx as MoveEntry | undefined) ?? contextMenu()?.entry;
			if (!entry) return;
			gameStore.deleteFromHere(entry.path);
			closeContextMenu();
		},
	});
	useAction({
		id: "board.flip",
		run: () =>
			configStore.setBoardOrientation((o) =>
				o === "white" ? "black" : "white",
			),
	});
	useAction({
		id: "board.toggle-drawings",
		run: () => configStore.setShowDrawingShapes((v) => !v),
	});
	useAction({
		id: "board.toggle-nav",
		run: () =>
			setLocalShowNavButtons((v) => !(v ?? configStore.showNavButtons())),
	});
	useAction({
		id: "game.toggle-clocks-hidden",
		run: () => configStore.setClocksHidden((v) => !v),
	});
	useAction({
		id: "game.toggle-clocks-seconds",
		run: () => configStore.setClocksShowSeconds((v) => !v),
	});
	useAction({
		id: "game.toggle-clocks-fractional",
		run: () => configStore.setClocksShowFractional((v) => !v),
	});

	onMount(() => {
		installCloseListener();
		onCleanup(() => {
			closeListenerDisposed = true;
			unlistenClose?.();
			unlistenClose = undefined;
		});
	});

	onMount(() => {
		window.addEventListener("mousemove", handleMouseMove);
		window.addEventListener("mouseup", endResize);
		onCleanup(() => {
			stopPlay();
			window.removeEventListener("mousemove", handleMouseMove);
			window.removeEventListener("mouseup", endResize);
			const label = windowLabel();
			if (label) removeBoardState(label);
		});
	});

	return (
		<GameStoreProvider store={gameStore}>
			<GameViewerConfigProvider store={configStore}>
				<div
					class="game-viewer"
					classList={{ "game-viewer--resizing": isResizing() }}
				>
					<div class="game-viewer__header">
						<GameToolbar
							dispatch={dispatch}
							isSaving={isSaving()}
							isReadOnly={props.format === "chessbase"}
						/>
						<Show when={gameStore.gameData() && !gameStore.loading()}>
							<div
								class="game-viewer__header-tabs"
								style={{ width: `${movesWidth()}%` }}
							>
								<ViewerSideTabs
									value={sideTab.tab()}
									onChange={sideTab.setTab}
								/>
							</div>
						</Show>
					</div>
					<Show when={gameStore.loading()}>
						<LoadingState class="loading-state--text" label="Loading game..." />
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
										legalMoves={gameStore.currentLegalMoves()}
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
										onPromotionNeeded={(from, to) => {
											setPromotionFrom(from);
											setPromotionTo(to);
											setShowPromotionDialog(true);
										}}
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
										isPlaying={configStore.isPlaying()}
									/>
								</Show>
							</div>
							<div class="game-viewer__divider" onMouseDown={startResize} />
							<div
								class="game-viewer__moves-area"
								style={{ width: `${movesWidth()}%` }}
								onWheel={handleWheel}
							>
								<div class="game-viewer__tab-panels">
									<Show when={sideTab.tab() === "notation"}>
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
										</div>
										<Show when={gameStore.gameData()!.initial_comment}>
											<div
												class="game-viewer__initial-comment"
												onDblClick={() => dispatch("game.edit-initial-comment")}
												onContextMenu={openInitialCommentMenu}
											>
												{gameStore.gameData()!.initial_comment}
											</div>
										</Show>
										<Show when={showClocks()}>
											<Clocks
												onContextMenu={(event) => {
													event.preventDefault();
													setClockMenu({ x: event.clientX, y: event.clientY });
												}}
											/>
										</Show>
										<MoveList
											onDoubleClick={(entry) => {
												dispatch("move.jump-to-ply", { path: entry.path });
												dispatch("game.edit-comment", entry);
											}}
											onContextMenu={handleContextMenu}
											onDrawingContextMenu={handleDrawingContextMenu}
										/>
									</Show>
									<Show when={sideTab.tab() === "book"}>
										<BookTab
											onHoverMove={setHoveredBookMove}
											onPlayMove={(uci) => void playBookMove(uci)}
										/>
									</Show>
									<Show when={sideTab.tab() === "training"}>
										<TrainingTab />
									</Show>
								</div>
								<Show when={configStore.showEnginePane()}>
									<EvalPane
										dispatch={dispatch}
										windowLabel={windowLabel()}
										onInfo={handleEngineInfo}
									/>
								</Show>
							</div>
						</div>
						<Show when={clockMenu()}>
							<ContextMenu
								x={clockMenu()!.x}
								y={clockMenu()!.y}
								onClose={closeClockMenu}
								class="game-viewer__context-menu game-viewer__clock-context-menu"
							>
								<label class="game-viewer__context-menu-item clocks__menu-item">
									<input
										type="checkbox"
										class="clocks__menu-checkbox"
										checked={configStore.clocksHidden()}
										onChange={() => {
											dispatch("game.toggle-clocks-hidden");
											closeClockMenu();
										}}
									/>
									<span class="game-viewer__context-menu-icon">
										<EyeSlashIcon size={14} />
									</span>
									<span>Hide clocks</span>
								</label>
								<label class="game-viewer__context-menu-item clocks__menu-item">
									<input
										type="checkbox"
										class="clocks__menu-checkbox"
										checked={configStore.clocksShowSeconds()}
										onChange={() => {
											dispatch("game.toggle-clocks-seconds");
											closeClockMenu();
										}}
									/>
									<span class="game-viewer__context-menu-icon">
										<ClockIcon size={14} />
									</span>
									<span>Show seconds</span>
								</label>
								<label class="game-viewer__context-menu-item clocks__menu-item">
									<input
										type="checkbox"
										class="clocks__menu-checkbox"
										checked={configStore.clocksShowFractional()}
										onChange={() => {
											dispatch("game.toggle-clocks-fractional");
											closeClockMenu();
										}}
									/>
									<span class="game-viewer__context-menu-icon">
										<ClockIcon size={14} />
									</span>
									<span>Show fractional seconds</span>
								</label>
							</ContextMenu>
						</Show>
						<Show when={initialCommentMenu()}>
							<ContextMenu
								x={initialCommentMenu()!.x}
								y={initialCommentMenu()!.y}
								onClose={closeInitialCommentMenu}
								class="game-viewer__context-menu"
							>
								<div
									class="game-viewer__context-menu-item"
									onClick={(e) => {
										e.stopPropagation();
										dispatch("game.edit-initial-comment");
										closeInitialCommentMenu();
									}}
								>
									<span class="game-viewer__context-menu-icon">
										<EditIcon size={14} />
									</span>
									Edit initial comment...
								</div>
							</ContextMenu>
						</Show>
						<Show when={showVariationSelector() && gameStore.currentNode()}>
							<VariationSelector
								parent={gameStore.currentNode()!}
								children={gameStore.currentNode()!.children}
								onSelect={selectVariation}
								onCancel={cancelVariationSelector}
							/>
						</Show>
						<Show when={showInsertDialog() && pendingInsertUci()}>
							<InsertMoveDialog
								uci={pendingInsertUci()!}
								canInsertVariation={
									gameStore.currentVariationDepth() < MAX_VARIATION_DEPTH
								}
								onInsertAsMainline={() => dispatch("move.insert-mainline")}
								onInsertAsVariation={() => dispatch("move.insert-variation")}
								onCancel={() => dispatch("move.cancel-insert")}
							/>
						</Show>
						<Show when={showPromotionDialog()}>
							<PromotionDialog
								color={gameStore.currentTurnColor()}
								destSquare={promotionTo()!}
								onSelect={(role) => dispatch("move.promote-pawn", { role })}
								onCancel={() => dispatch("move.cancel-promotion")}
							/>
						</Show>
						<Show when={pendingPaste()}>
							<PasteConflictDialog
								ply={pendingPaste()!.conflict.ply}
								bufferSan={pendingPaste()!.conflict.buffer_san}
								pastedSan={pendingPaste()!.conflict.pasted_san}
								canInsertVariation={
									pendingPaste()!.conflict.can_insert_variation
								}
								onInsertAsMainline={confirmPasteAsMainline}
								onInsertAsVariation={confirmPasteAsVariation}
								onCancel={cancelPasteDialog}
							/>
						</Show>
						<Show when={pendingPastePosition()}>
							<ConfirmDialog
								title="Set up initial position"
								message="Setting up a different initial position erases all moves and related annotations in this game."
								confirmLabel="Set position"
								danger
								onConfirm={confirmPastePosition}
								onCancel={cancelPastePosition}
							/>
						</Show>
						<Show when={showSaveDialog()}>
							<SaveGameDialog
								dbPath={saveDbLabel()}
								gameId={
									props.mode === "new" ? (gameStore.createdId() ?? 0) : gameId()
								}
								tags={gameStore.gameData()!.tags}
								initialFen={gameStore.gameData()!.initial_fen}
								format={props.format ?? "chess_browser"}
								isNew={props.mode === "new" && gameStore.createdId() === null}
								onSave={handleSave}
								onSaved={handleSaved}
								onCancel={closeSaveDialog}
							/>
						</Show>
						<Show when={contextMenu()}>
							<ContextMenu
								x={contextMenu()!.x}
								y={contextMenu()!.y}
								onClose={closeContextMenu}
								class="game-viewer__context-menu"
							>
								<Show when={contextMenu()!.drawingsOnly}>
									<div
										class="game-viewer__context-menu-item"
										onClick={(e) => {
											const entry = contextMenu()!.entry;
											e.stopPropagation();
											dispatch("game.remove-drawings", entry);
											closeContextMenu();
										}}
									>
										<span class="game-viewer__context-menu-icon">
											<EraserIcon size={14} />
										</span>
										Remove all drawings
									</div>
								</Show>
								<Show when={!contextMenu()!.drawingsOnly}>
									<div
										class="game-viewer__context-menu-item"
										onClick={(e) => {
											const entry = contextMenu()!.entry;
											e.stopPropagation();
											dispatch("game.edit-comment", entry);
											closeContextMenu();
										}}
									>
										<span class="game-viewer__context-menu-icon">
											<EditIcon size={14} />
										</span>
										Edit comment...
									</div>
									<Show when={isFirstWhiteMove(contextMenu()!.entry)}>
										<div
											class="game-viewer__context-menu-item"
											onClick={(e) => {
												e.stopPropagation();
												dispatch("game.edit-initial-comment");
												closeContextMenu();
											}}
										>
											<span class="game-viewer__context-menu-icon">
												<EditIcon size={14} />
											</span>
											{gameStore.gameData()!.initial_comment
												? "Edit initial comment..."
												: "Add initial comment..."}
										</div>
									</Show>
									<div
										class="game-viewer__context-menu-item"
										classList={{
											"game-viewer__context-menu-item--disabled":
												contextMenu()!.entry.comment == null,
										}}
										title={
											contextMenu()!.entry.comment == null
												? "No comment on this move"
												: undefined
										}
										onClick={(e) => {
											if (contextMenu()!.entry.comment == null) return;
											const entry = contextMenu()!.entry;
											e.stopPropagation();
											dispatch("game.remove-comment", entry);
											closeContextMenu();
										}}
									>
										<span class="game-viewer__context-menu-icon">
											<DeleteIcon size={14} />
										</span>
										Remove comment
									</div>
									<div
										class="game-viewer__context-menu-item"
										onClick={(e) => {
											const entry = contextMenu()!.entry;
											e.stopPropagation();
											dispatch("game.edit-annotations", entry);
											closeContextMenu();
										}}
									>
										<span class="game-viewer__context-menu-icon">
											<EditIcon size={14} />
										</span>
										Edit annotations...
									</div>
									<div
										class="game-viewer__context-menu-item"
										classList={{
											"game-viewer__context-menu-item--disabled":
												!contextMenu()!.entry.is_variation,
										}}
										title={
											contextMenu()!.entry.is_variation
												? undefined
												: "Not available on the main line"
										}
										onClick={(e) => {
											if (!contextMenu()!.entry.is_variation) return;
											const entry = contextMenu()!.entry;
											e.stopPropagation();
											dispatch("game.delete-variation", entry);
											closeContextMenu();
										}}
									>
										<span class="game-viewer__context-menu-icon">
											<DeleteIcon size={14} />
										</span>
										Delete variation
									</div>
									<div
										class="game-viewer__context-menu-item"
										classList={{
											"game-viewer__context-menu-item--disabled":
												!contextMenu()!.entry.is_variation,
										}}
										title={
											contextMenu()!.entry.is_variation
												? undefined
												: "Not available on the main line"
										}
										onClick={(e) => {
											if (!contextMenu()!.entry.is_variation) return;
											const entry = contextMenu()!.entry;
											e.stopPropagation();
											dispatch("game.promote-variation", entry);
											closeContextMenu();
										}}
									>
										<span class="game-viewer__context-menu-icon">
											<ArrowUpIcon size={14} />
										</span>
										Promote variation
									</div>
									<div
										class="game-viewer__context-menu-item"
										onClick={(e) => {
											const entry = contextMenu()!.entry;
											e.stopPropagation();
											dispatch("game.delete-from-here", entry);
											closeContextMenu();
										}}
									>
										<span class="game-viewer__context-menu-icon">
											<DeleteIcon size={14} />
										</span>
										Delete from here
									</div>
								</Show>
							</ContextMenu>
						</Show>
						<Show when={editTarget()}>
							<EditMoveDialog
								moveLabel={editTarget()!.moveLabel}
								initialComment={editTarget()!.comment}
								tags={editTarget()!.tags}
								clockTag={editTarget()!.clockTag}
								initialNags={editTarget()!.nags}
								activePane={editTarget()!.activePane}
								onSave={saveEdit}
								onCancel={cancelEdit}
							/>
						</Show>
						<Show when={showInitialCommentDialog()}>
							<EditInitialCommentDialog
								initialComment={gameStore.gameData()!.initial_comment ?? ""}
								initialTags={gameStore.gameData()!.initial_tags}
								clockTag={gameStore.gameData()!.clock_tag}
								onSave={saveInitialComment}
								onCancel={cancelInitialCommentEditor}
							/>
						</Show>
						<Show when={showClearDialog()}>
							<ClearAnnotationsDialog
								onConfirm={handleClearAnnotations}
								onCancel={() => setShowClearDialog(false)}
							/>
						</Show>
						<Show
							when={
								showSetPositionDialog() &&
								gameStore.gameData() !== null &&
								!gameStore.loading()
							}
						>
							<SetPositionDialog
								initialFen={gameStore.currentFen()}
								hasMoves={(gameStore.gameData()?.tree.children.length ?? 0) > 0}
								onConfirm={handleSetPosition}
								onCancel={() => setShowSetPositionDialog(false)}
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
									resetEvalWriteCursor();
									configStore.setSelectedEngineIndex(payload.selectedIndex);
									configStore.setMaxDepth(payload.maxDepth);
									configStore.setStopAtMaxDepth(payload.stopAtMaxDepth);
									configStore.setWriteEvalPolicy(payload.writeEvalPolicy);
									configStore.setLines(payload.lines);
									if (!restartAnalysis && policyChanged && currentInfo) {
										handleEngineInfo(currentInfo);
									}
								}}
								onEngineConfigSaved={(engine, index) => {
									resetEvalWriteCursor();
									configStore.setEnginesList((prev) => {
										const next = [...prev];
										if (index >= 0 && index < next.length) next[index] = engine;
										return next;
									});
								}}
								onClose={() => setShowEngineSettings(false)}
							/>
						</Show>
						<Show when={showUnsavedDialog()}>
							<UnsavedChangesDialog
								busy={closingWindow()}
								saving={isSaving()}
								onDiscard={discardAndClose}
								onSaveAndQuit={saveAndQuit}
								onCancel={() => setShowUnsavedDialog(false)}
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
