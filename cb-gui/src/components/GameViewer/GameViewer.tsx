import {
	createEffect,
	createMemo,
	createSignal,
	onCleanup,
	onMount,
	Show,
} from "solid-js";
import {
	applyPasteGame,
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
	readClipboardText,
	removeBoardState,
	saveGame,
	setBoardState,
	treeToAnnotations,
	validateMove,
	writeClipboardText,
} from "../../commands";
import {
	applyEvalPolicy,
	formatEvalTag,
	isWriteEvalPolicy,
} from "../../lib/evaluation";
import {
	drawingShapesToTags,
	tagsToDrawingShapes,
} from "../../lib/drawingAnnotations";
import { useTauriEvent } from "../../lib/composables";
import { showError, showInfo, showSuccess } from "../../notify";
import type {
	ClipboardPaneKind,
	CommentTag,
	DbKind,
	EngineConfig,
	EngineInfo,
	GameTagsView,
	GameTreeNode,
	GameViewData,
	MoveEntry,
	MoveResultDto,
	PasteConflict,
	PasteMode,
} from "../../types";
import type { DrawShape } from "@lichess-org/chessground/draw";
import {
	loadMovesWidth,
	loadMovesWidthPercent,
	saveMovesWidthPercent,
} from "../../utils";
import {
	destroyCurrentWindow,
	getCurrentWindowLabel,
	listenCurrentWindowCloseRequested,
	setCurrentWindowTitle,
} from "../../webview";
import { StatusMessage } from "../ui/StatusMessage";
import { ContextMenu } from "../ui/ContextMenu";
import { LoadingState } from "../ui/LoadingState";
import {
	ArrowUpIcon,
	ClockIcon,
	DeleteIcon,
	EditIcon,
	EraserIcon,
	EyeSlashIcon,
} from "../icons";
import { BoardSettingsModal } from "./BoardSettingsModal";
import { MoveNavigator } from "./MoveNavigator";
import { BoardViewToolbar } from "./BoardViewToolbar";
import { Chessboard } from "./Chessboard";
import { ClearAnnotationsDialog } from "./ClearAnnotationsDialog";
import { Clocks, hasClockAnnotations } from "./Clocks";
import { EditMoveDialog, type EditMovePane } from "./EditMoveDialog";
import { EngineSettingsModal } from "./EngineSettingsModal";
import { EvalPane } from "./EvalPane";
import { GameToolbar } from "./GameToolbar";
import { InsertMoveDialog } from "./InsertMoveDialog";
import { PromotionDialog } from "./PromotionDialog";
import { MoveList } from "./MoveList";
import { PasteConflictDialog } from "./PasteConflictDialog";
import { SaveGameDialog } from "./SaveGameDialog";
import { UnsavedChangesDialog } from "./UnsavedChangesDialog";
import { VariationSelector } from "./VariationSelector";
import "./GameViewer.css";

interface GameViewerProps {
	dbPath: string;
	gameId?: number;
	format?: DbKind | "clipboard";
	pane?: ClipboardPaneKind;
	mode?: "view" | "new";
}

interface HistoryEntry {
	data: GameViewData;
	path: number[];
}

const DEFAULT_MAX_HISTORY = 100;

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

function editableGameSnapshot(data: GameViewData): string {
	return JSON.stringify({
		initial_comment: data.initial_comment,
		initial_tags: data.initial_tags,
		tree: data.tree,
		tags: data.tags,
	});
}

export function GameViewer(props: GameViewerProps) {
	// Mirrors `MAX_VARIATION_DEPTH` in chess_browser_core::annotation; the
	// backend enforces the actual limit, this only disables the UI choice.
	const MAX_VARIATION_DEPTH = 4;
	const [gameData, setGameData] = createSignal<GameViewData | null>(null);
	const [savedSnapshot, setSavedSnapshot] = createSignal<string | null>(null);
	const [currentPath, setCurrentPath] = createSignal<number[]>([]);
	const [loading, setLoading] = createSignal(true);
	const [error, setError] = createSignal<string | null>(null);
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
	const [clocksHidden, setClocksHidden] = createSignal(false);
	const [clocksShowSeconds, setClocksShowSeconds] = createSignal(true);
	const [clocksShowFractional, setClocksShowFractional] = createSignal(true);
	const [boardOrientation, setBoardOrientation] = createSignal<
		"white" | "black"
	>("white");
	const [showDrawingShapes, setShowDrawingShapes] = createSignal(true);
	const [showBoardSettings, setShowBoardSettings] = createSignal(false);
	const [editTarget, setEditTarget] = createSignal<{
		path: number[];
		comment: string;
		tags: CommentTag[];
		nags: number[];
		moveLabel: string;
		activePane: EditMovePane;
	} | null>(null);
	const [showSaveDialog, setShowSaveDialog] = createSignal(false);
	const [isSaving, setIsSaving] = createSignal(false);
	const [createdId, setCreatedId] = createSignal<number | null>(null);
	const [pendingPaste, setPendingPaste] = createSignal<{
		pgn: string;
		conflict: PasteConflict;
	} | null>(null);
	const [showClearDialog, setShowClearDialog] = createSignal(false);
	const [showUnsavedDialog, setShowUnsavedDialog] = createSignal(false);
	const [closingWindow, setClosingWindow] = createSignal(false);
	const [latestEngineInfo, setLatestEngineInfo] =
		createSignal<EngineInfo | null>(null);
	const [maxHistory, setMaxHistory] = createSignal(DEFAULT_MAX_HISTORY);
	const [maxDepth, setMaxDepth] = createSignal(18);
	const [enginesList, setEnginesList] = createSignal<EngineConfig[]>([]);
	const [selectedEngineIndex, setSelectedEngineIndex] = createSignal<
		number | null
	>(null);
	const [stopAtMaxDepth, setStopAtMaxDepth] = createSignal(true);
	const [writeEvalPolicy, setWriteEvalPolicy] = createSignal<string | null>(
		null,
	);
	const [lines, setLines] = createSignal(1);
	const [showEngineSettings, setShowEngineSettings] = createSignal(false);
	const isDirty = createMemo(() => {
		const data = gameData();
		const saved = savedSnapshot();
		return (
			data !== null && saved !== null && editableGameSnapshot(data) !== saved
		);
	});
	const gameId = () => props.gameId ?? 0;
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
	const [boardResizeKey, setBoardResizeKey] = createSignal(0);
	const [undoStack, setUndoStack] = createSignal<HistoryEntry[]>([]);
	const [redoStack, setRedoStack] = createSignal<HistoryEntry[]>([]);
	const canUndo = createMemo(() => undoStack().length > 0);
	const canRedo = createMemo(() => redoStack().length > 0);

	let playTimer: ReturnType<typeof setInterval> | null = null;
	const [isPlaying, setIsPlaying] = createSignal(false);
	const [autoplayIntervalMs, setAutoplayIntervalMs] = createSignal(3000);
	const [clockPaneMode, setClockPaneMode] = createSignal<
		"always" | "when_available" | "never"
	>("when_available");
	const [enginePaneMode, setEnginePaneMode] = createSignal<
		"always" | "when_available" | "never"
	>("always");
	const [mouseWheelMode, setMouseWheelMode] = createSignal<
		"mainline" | "prompt" | "none"
	>("mainline");
	const [showNavButtons, setShowNavButtons] = createSignal(true);
	const [showDests, setShowDests] = createSignal(true);
	const [draggable, setDraggable] = createSignal(true);
	const [highlightLastMove, setHighlightLastMove] = createSignal(true);
	const [highlightCheck, setHighlightCheck] = createSignal(true);
	const [showCoordinates, setShowCoordinates] = createSignal(true);
	const [animationDuration, setAnimationDuration] = createSignal(150);

	const hasClocks = createMemo(() => {
		const data = gameData();
		return data !== null && hasClockAnnotations(data.tree);
	});
	const showClocks = createMemo(() => {
		switch (clockPaneMode()) {
			case "never":
				return false;
			case "always":
				return true;
			case "when_available":
				return hasClocks();
		}
	});
	const showEnginePane = createMemo(() => {
		switch (enginePaneMode()) {
			case "never":
				return false;
			case "always":
				return true;
			case "when_available":
				return selectedEngine() !== null;
		}
	});
	const saveDbLabel = () =>
		props.format === "clipboard"
			? `Clipboard (${props.pane === "scratch" ? "App scratch" : "System clipboard"})`
			: props.dbPath;

	const selectedEngine = createMemo(() => {
		const index = selectedEngineIndex();
		if (index == null) return null;
		return enginesList()[index] ?? null;
	});

	const [windowLabel, setWindowLabel] = createSignal<string | null>(null);

	function pushHistory() {
		const data = gameData();
		if (!data) return;
		setUndoStack((prev) => [
			...prev.slice(-(maxHistory() - 1)),
			{ data: structuredClone(data), path: currentPath() },
		]);
		setRedoStack([]);
	}

	function undo() {
		const stack = undoStack();
		const entry = stack[stack.length - 1];
		const current = gameData();
		if (!entry || !current) return;
		setUndoStack((prev) => prev.slice(0, -1));
		setRedoStack((prev) => [
			...prev,
			{ data: structuredClone(current), path: currentPath() },
		]);
		setGameData(structuredClone(entry.data));
		setCurrentPath(entry.path);
	}

	function redo() {
		const stack = redoStack();
		const entry = stack[stack.length - 1];
		const current = gameData();
		if (!entry || !current) return;
		setRedoStack((prev) => prev.slice(0, -1));
		setUndoStack((prev) => [
			...prev.slice(-(maxHistory() - 1)),
			{ data: structuredClone(current), path: currentPath() },
		]);
		setGameData(structuredClone(entry.data));
		setCurrentPath(entry.path);
	}

	function getNodeAt(tree: GameTreeNode, path: number[]): GameTreeNode {
		let node = tree;
		for (const i of path) {
			node = node.children[i];
		}
		return node;
	}

	function clearAnnotationsRecursive(
		node: GameTreeNode,
		opts: { nags: boolean; variations: boolean; comments: boolean },
	) {
		if (opts.nags) node.nags = [];
		if (opts.comments) {
			node.comment = null;
			node.tags = [];
		}
		if (opts.variations && node.children.length > 1) {
			node.children = [node.children[0]];
		}
		for (const child of node.children) {
			clearAnnotationsRecursive(child, opts);
		}
	}

	onMount(async () => {
		setWindowLabel(await getCurrentWindowLabel());

		try {
			const config = await getConfig();
			if (config.maxHistory != null && config.maxHistory > 0) {
				setMaxHistory(config.maxHistory);
			}
			if (config.maxDepth != null && config.maxDepth > 0) {
				setMaxDepth(config.maxDepth);
			}
			const engines = config.engines ?? [];
			setEnginesList(engines);
			setSelectedEngineIndex(engines.length > 0 ? 0 : null);
			setWriteEvalPolicy(config.writeEvalPolicy ?? "never");
			const primaryMultiPv = engines[0]?.settings.multiPv ?? 1;
			setLines(Math.max(1, Math.min(12, primaryMultiPv)));
			const gv = config.gameViewer;
			if (gv?.autoplayIntervalMs != null && gv.autoplayIntervalMs > 0) {
				setAutoplayIntervalMs(gv.autoplayIntervalMs);
			}
			if (gv?.clockPane) setClockPaneMode(gv.clockPane);
			if (gv?.enginePane) setEnginePaneMode(gv.enginePane);
			if (gv?.mouseWheel) setMouseWheelMode(gv.mouseWheel);
			if (gv?.showNavigationButtons != null) setShowNavButtons(gv.showNavigationButtons);
			if (gv?.boardOrientation && gv.boardOrientation !== "last_used") {
				setBoardOrientation(gv.boardOrientation);
			}
			const bb = config.boardBehavior;
			if (bb) {
				if (bb.showDests != null) setShowDests(bb.showDests);
				if (bb.draggable != null) setDraggable(bb.draggable);
				if (bb.highlightLastMove != null) setHighlightLastMove(bb.highlightLastMove);
				if (bb.highlightCheck != null) setHighlightCheck(bb.highlightCheck);
				if (bb.showCoordinates != null) setShowCoordinates(bb.showCoordinates);
			}
			if (config.boardAnimationDuration != null) setAnimationDuration(config.boardAnimationDuration);
		} catch {
			// use default
		}

		try {
			const isPgn = props.format === "pgn";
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
						: await loadGame(props.dbPath, gameId());
				await setCurrentWindowTitle(buildGameWindowTitle(data.tags, gameId()));
			}
			setGameData(data);
			setSavedSnapshot(editableGameSnapshot(data));
		} catch (e) {
			setError(extractError(e).message);
		} finally {
			setLoading(false);
		}
	});

	useTauriEvent("config-changed", async () => {
		try {
			const config = await getConfig();
			const bb = config.boardBehavior;
			if (bb) {
				if (bb.showDests != null) setShowDests(bb.showDests);
				if (bb.draggable != null) setDraggable(bb.draggable);
				if (bb.highlightLastMove != null) setHighlightLastMove(bb.highlightLastMove);
				if (bb.highlightCheck != null) setHighlightCheck(bb.highlightCheck);
				if (bb.showCoordinates != null) setShowCoordinates(bb.showCoordinates);
			}
			if (config.boardAnimationDuration != null) setAnimationDuration(config.boardAnimationDuration);
			const gv = config.gameViewer;
			if (gv?.autoplayIntervalMs != null && gv.autoplayIntervalMs > 0) {
				setAutoplayIntervalMs(gv.autoplayIntervalMs);
			}
		} catch {
			// ignore
		}
	});

	createEffect(() => {
		const label = windowLabel();
		const fen = currentFen();
		if (label && fen) {
			setBoardState(label, document.title, fen);
		}
	});

	const currentNode = createMemo(() => {
		const data = gameData();
		if (!data) return null;
		return getNodeAt(data.tree, currentPath());
	});

	const currentFen = createMemo(() => currentNode()?.fen ?? "");
	const currentTurnColor = createMemo(
		() => (currentNode()?.turn_color ?? "white") as "white" | "black",
	);
	const currentIsCheck = createMemo(() => currentNode()?.is_check ?? false);
	const currentLegalMoves = createMemo(
		() => (currentNode()?.legal_moves ?? {}) as Record<string, string[]>,
	);
	const currentDrawingTags = createMemo(() => {
		const data = gameData();
		if (!data) return [];
		return currentPath().length === 0
			? data.initial_tags
			: (currentNode()?.tags ?? []);
	});
	const currentDrawingShapes = createMemo(() =>
		tagsToDrawingShapes(currentDrawingTags()),
	);

	const currentLastMove = createMemo((): [string, string] | null => {
		const uci = currentNode()?.uci;
		if (!uci || uci.length < 4) return null;
		return [uci.substring(0, 2), uci.substring(2, 4)];
	});

	const canGoBack = createMemo(() => currentPath().length > 0);
	const canGoForward = createMemo(
		() => (currentNode()?.children.length ?? 0) > 0,
	);

	// Number of non-mainline child steps in the current path: how deep a new
	// variation inserted here would sit inside the variation tree.
	const currentVariationDepth = createMemo(
		() => currentPath().filter((i) => i > 0).length,
	);

	let evalWritePositionKey: string | null = null;
	let lastEvalDepth = 0;
	let evalHistoryKey: string | null = null;
	let suppressAutoEvalWrites = false;
	let allowWindowClose = false;
	let unlistenClose: (() => void) | undefined;
	let closeListenerDisposed = false;

	const installCloseListener = () => {
		void listenCurrentWindowCloseRequested((event) => {
			if (allowWindowClose || !isDirty()) return;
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
		const positionKey = `${currentPath().join("/")}|${currentFen()}`;
		if (positionKey === evalWritePositionKey) return;
		resetEvalWriteCursor();
		evalWritePositionKey = positionKey;
		setLatestEngineInfo(null);
	});

	function handleEngineInfo(info: EngineInfo) {
		setLatestEngineInfo(info);
		if (!info.fen || info.fen !== currentFen()) return;

		const positionKey = `${currentPath().join("/")}|${info.fen}`;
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
		const policy = writeEvalPolicy();
		if (!isWriteEvalPolicy(policy)) return;
		const value = formatEvalTag(info.lines[0], depth);
		if (value == null) return;

		const data = gameData();
		if (!data || suppressAutoEvalWrites) return;
		lastEvalDepth = depth;
		const path = currentPath();
		const currentTags =
			path.length === 0 ? data.initial_tags : getNodeAt(data.tree, path).tags;
		const result = applyEvalPolicy(
			currentTags,
			value,
			depth,
			Math.max(1, maxDepth()),
			policy,
		);
		if (!result.changed) return;

		if (evalHistoryKey !== positionKey) {
			pushHistory();
			evalHistoryKey = positionKey;
		}
		setGameData((prev) => {
			if (!prev) return prev;
			const next = structuredClone(prev);
			if (path.length === 0) {
				next.initial_tags = result.tags;
			} else {
				getNodeAt(next.tree, path).tags = result.tags;
			}
			return next;
		});
	}

	function stopPlay() {
		if (playTimer !== null) {
			clearInterval(playTimer);
			playTimer = null;
		}
		setIsPlaying(false);
	}

	function togglePlay() {
		if (isPlaying()) {
			stopPlay();
		} else {
			const node = currentNode();
			if (!node || node.children.length === 0) return;
			setIsPlaying(true);
			playTimer = setInterval(() => {
				const n = currentNode();
				if (!n || n.children.length === 0) {
					stopPlay();
					return;
				}
				setCurrentPath((prev) => [...prev, 0]);
			}, autoplayIntervalMs());
		}
	}

	function goForward(mainlineOnly: boolean = false) {
		stopPlay();
		const node = currentNode();
		if (!node || node.children.length === 0) return;

		if (!mainlineOnly && node.children.length > 1) {
			setPendingForwardPath(currentPath());
			setShowVariationSelector(true);
			return;
		}

		setCurrentPath((prev) => [...prev, 0]);
	}

	function goBackward() {
		stopPlay();
		const path = currentPath();
		if (path.length === 0) return;
		setCurrentPath(path.slice(0, -1));
	}

	function goToStart() {
		stopPlay();
		setCurrentPath([]);
	}

	function goToEnd() {
		stopPlay();
		const data = gameData();
		if (!data) return;

		const path: number[] = [];
		let node = data.tree;
		while (node.children.length > 0) {
			path.push(0);
			node = node.children[0];
		}
		setCurrentPath(path);
	}

	function jumpToPly(path?: number[]) {
		if (path !== undefined) {
			stopPlay();
			setCurrentPath(path);
		}
	}

	async function selectVariation(childIndex: number) {
		setShowVariationSelector(false);
		const branchPath = pendingForwardPath();
		if (branchPath === null) return;

		stopPlay();
		setCurrentPath([...branchPath, childIndex]);
		setPendingForwardPath(null);
	}

	function cancelVariationSelector() {
		setShowVariationSelector(false);
		setPendingForwardPath(null);
	}

	async function handleUserMove(from: string, to: string, promotion?: string) {
		stopPlay();
		const data = gameData();
		if (!data) return;

		const uci = from + to + (promotion ?? "");
		const path = currentPath();
		const node = getNodeAt(data.tree, path);

		for (let i = 0; i < node.children.length; i++) {
			if (node.children[i].uci === uci) {
				setCurrentPath([...path, i]);
				return;
			}
		}

		try {
			const result = await validateMove(node.fen, uci);

			if (node.children.length === 0) {
				insertMoveAsMainline(uci, result);
			} else {
				setPendingInsertUci(uci);
				setPendingInsertResult(result);
				setShowInsertDialog(true);
			}
		} catch {
			return;
		}
	}

	function handlePromotionNeeded(from: string, to: string) {
		setPromotionFrom(from);
		setPromotionTo(to);
		setShowPromotionDialog(true);
	}

	function handlePromotionSelect(role: "queen" | "rook" | "bishop" | "knight") {
	 setShowPromotionDialog(false);
		const from = promotionFrom();
		const to = promotionTo();
		setPromotionFrom(null);
		setPromotionTo(null);
		if (!from || !to) return;
		const suffix =
			role === "queen" ? "q" : role === "rook" ? "r" : role === "bishop" ? "b" : "n";
		void handleUserMove(from, to, suffix);
	}

	function handlePromotionCancel() {
		setShowPromotionDialog(false);
		setPromotionFrom(null);
		setPromotionTo(null);
		setBoardResetKey((k) => k + 1);
	}

	function handleDrawingChange(shapes: DrawShape[]) {
		const data = gameData();
		if (!data) return;
		const path = currentPath();
		const previousTags = currentDrawingTags();
		const nextTags = drawingShapesToTags(shapes, previousTags);
		if (
			nextTags.length === previousTags.length &&
			nextTags.every(
				(tag, index) =>
					tag.key === previousTags[index]?.key &&
					tag.value === previousTags[index]?.value,
			)
		)
			return;

		pushHistory();
		setGameData((prev) => {
			if (!prev) return prev;
			const next = structuredClone(prev);
			if (path.length === 0) next.initial_tags = nextTags;
			else getNodeAt(next.tree, path).tags = nextTags;
			return next;
		});
	}

	async function confirmInsertAsMainline() {
		const uci = pendingInsertUci();
		const result = pendingInsertResult();
		if (!uci || !result) return;
		insertMoveAsMainline(uci, result);
	}

	async function confirmInsertAsVariation() {
		const uci = pendingInsertUci();
		const result = pendingInsertResult();
		if (!uci || !result) return;
		insertMoveAsVariation(uci, result);
	}

	function insertMoveAsMainline(uci: string, result: MoveResultDto) {
		const path = currentPath();
		pushHistory();
		setShowInsertDialog(false);
		setPendingInsertUci(null);
		setPendingInsertResult(null);

		setGameData((prev) => {
			if (!prev) return prev;

			const newTree = structuredClone(prev.tree);
			const parent = getNodeAt(newTree, path);

			const newNode: GameTreeNode = {
				fen: result.fen,
				turn_color: result.turn_color,
				is_check: result.is_check,
				legal_moves: result.legal_moves,
				san: result.san,
				uci,
				nags: [],
				comment: null,
				tags: [],
				children: [],
			};

			parent.children = [newNode, ...parent.children];
			return { ...prev, tree: newTree };
		});

		setCurrentPath([...path, 0]);
	}

	function insertMoveAsVariation(uci: string, result: MoveResultDto) {
		const path = currentPath();
		const data = gameData();
		const prevNode = data ? getNodeAt(data.tree, path) : null;
		const varIndex = prevNode ? prevNode.children.length : 0;

		pushHistory();
		setShowInsertDialog(false);
		setPendingInsertUci(null);
		setPendingInsertResult(null);

		setGameData((prev) => {
			if (!prev) return prev;

			const newTree = structuredClone(prev.tree);
			const parent = getNodeAt(newTree, path);

			parent.children.push({
				fen: result.fen,
				turn_color: result.turn_color,
				is_check: result.is_check,
				legal_moves: result.legal_moves,
				san: result.san,
				uci,
				nags: [],
				comment: null,
				tags: [],
				children: [],
			});

			return { ...prev, tree: newTree };
		});

		setCurrentPath([...path, varIndex]);
	}

	function cancelInsertDialog() {
		setShowInsertDialog(false);
		setPendingInsertUci(null);
		setPendingInsertResult(null);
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

	// For the clicked move, locates the top-level variation branch it belongs
	// to: the sibling node at the first path index > 0, plus its parent path.
	function variationBranch(
		path: number[],
	): { parentPath: number[]; branchIndex: number } | null {
		for (let i = 0; i < path.length; i++) {
			if (path[i] > 0) {
				return { parentPath: path.slice(0, i), branchIndex: i };
			}
		}
		return null;
	}

	function deleteVariation() {
		const menu = contextMenu();
		if (!menu) return;
		const branch = variationBranch(menu.entry.path);
		if (!branch) return;

		const parentPath = branch.parentPath;
		pushHistory();
		setGameData((prev) => {
			if (!prev) return prev;
			const newTree = structuredClone(prev.tree);
			const parent = getNodeAt(newTree, parentPath);
			parent.children.splice(branch.branchIndex, 1);
			return { ...prev, tree: newTree };
		});

		setCurrentPath(parentPath);
		closeContextMenu();
	}

	function promoteVariation() {
		const menu = contextMenu();
		if (!menu) return;
		const branch = variationBranch(menu.entry.path);
		if (!branch) return;

		const parentPath = branch.parentPath;
		pushHistory();
		setGameData((prev) => {
			if (!prev) return prev;
			const newTree = structuredClone(prev.tree);
			const parent = getNodeAt(newTree, parentPath);
			const [promoted] = parent.children.splice(branch.branchIndex, 1);
			parent.children.unshift(promoted);
			return { ...prev, tree: newTree };
		});

		setCurrentPath([...parentPath, 0]);
		closeContextMenu();
	}

	function deleteFromHere() {
		const menu = contextMenu();
		if (!menu) return;

		const path = menu.entry.path;
		const parentPath = path.slice(0, -1);
		const index = path[path.length - 1];
		pushHistory();
		setGameData((prev) => {
			if (!prev) return prev;
			const newTree = structuredClone(prev.tree);
			const parent = getNodeAt(newTree, parentPath);
			parent.children.splice(index, 1);
			return { ...prev, tree: newTree };
		});

		setCurrentPath(parentPath);
		closeContextMenu();
	}

	function formatMoveLabel(entry: MoveEntry): string {
		return `${entry.move_number}${entry.is_white ? "." : "..."}${entry.san}`;
	}

	function openMoveEditor(entry: MoveEntry, activePane: EditMovePane) {
		const data = gameData();
		if (!data) return;
		const node = getNodeAt(data.tree, entry.path);
		setEditTarget({
			path: entry.path,
			comment: node.comment ?? "",
			tags: node.tags,
			nags: node.nags,
			moveLabel: formatMoveLabel(entry),
			activePane,
		});
		closeContextMenu();
	}

	function openCommentEditor() {
		const menu = contextMenu();
		if (!menu) return;
		openMoveEditor(menu.entry, "comment");
	}

	function removeComment() {
		const menu = contextMenu();
		if (!menu || menu.entry.comment == null) return;

		const path = menu.entry.path;
		pushHistory();
		setGameData((prev) => {
			if (!prev) return prev;
			const newTree = structuredClone(prev.tree);
			const node = getNodeAt(newTree, path);
			node.comment = null;
			node.tags = [];
			return { ...prev, tree: newTree };
		});

		closeContextMenu();
	}

	function removeDrawings() {
		const menu = contextMenu();
		if (!menu) return;

		const path = menu.entry.path;
		pushHistory();
		setGameData((prev) => {
			if (!prev) return prev;
			const next = structuredClone(prev);
			const node = getNodeAt(next.tree, path);
			node.tags = node.tags.filter(
				(tag) => tag.key !== "%csl" && tag.key !== "%cal",
			);
			return next;
		});
		closeContextMenu();
	}

	function openAnnotationEditor() {
		const menu = contextMenu();
		if (!menu) return;
		openMoveEditor(menu.entry, "annotations");
	}

	function saveEdit(result: {
		comment: string | null;
		tags: CommentTag[];
		nags: number[];
	}) {
		const target = editTarget();
		if (!target) return;

		pushHistory();
		setGameData((prev) => {
			if (!prev) return prev;
			const newTree = structuredClone(prev.tree);
			const node = getNodeAt(newTree, target.path);
			node.comment = result.comment;
			node.tags = result.tags;
			node.nags = result.nags;
			return { ...prev, tree: newTree };
		});

		setCurrentPath(target.path);
		setEditTarget(null);
	}

	function cancelEdit() {
		setEditTarget(null);
	}

	function handleClearAnnotations(selections: {
		nags: boolean;
		variations: boolean;
		comments: boolean;
	}) {
		if (!selections.nags && !selections.variations && !selections.comments) {
			setShowClearDialog(false);
			return;
		}
		pushHistory();
		setGameData((prev) => {
			if (!prev) return prev;
			const newTree = structuredClone(prev.tree);
			clearAnnotationsRecursive(newTree, selections);
			return { ...prev, tree: newTree };
		});
		setShowClearDialog(false);
	}

	function openSaveDialog() {
		suppressAutoEvalWrites = true;
		setShowSaveDialog(true);
	}

	function closeSaveDialog() {
		suppressAutoEvalWrites = false;
		setShowSaveDialog(false);
		const info = latestEngineInfo();
		if (info) handleEngineInfo(info);
	}

	function isPersistedGame() {
		return props.mode !== "new" || createdId() !== null;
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
		const data = gameData();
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

	async function persistGame(tags: GameTagsView): Promise<void> {
		const data = gameData();
		if (!data) return;
		const isPgn = props.format === "pgn";
		const isClipboard = props.format === "clipboard";
		const annotations = await treeToAnnotations(
			data.initial_comment,
			data.initial_tags,
			data.tree,
		);
		const existingId = createdId();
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
			setCreatedId(id);
		} else {
			const id = existingId ?? gameId();
			if (isClipboard) {
				const result = await clipboardSaveGame(
					props.pane ?? "system",
					id,
					data.initial_comment,
					data.initial_tags,
					annotations.moves,
					tags,
				);
				if (result.writeBackFailed) {
					showError(
						"Saved to app scratch",
						"The system clipboard could not be rewritten, so the game was preserved in the app scratch.",
					);
				}
			} else {
				const save = isPgn ? pgnSaveGame : saveGame;
				await save(
					props.dbPath,
					id,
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

	async function handleDirectSave() {
		if (isSaving()) return;
		const data = gameData();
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

	function handleSaved(tags: GameTagsView) {
		const id = createdId() ?? gameId();
		const current = gameData();
		if (!current) return;
		pushHistory();
		const saved = { ...current, tags };
		setGameData(saved);
		setSavedSnapshot(editableGameSnapshot(saved));
		void refreshWindowTitle(tags, id);
		showSuccess("Game saved", `Game #${id} saved successfully.`);
	}

	async function handleCopyGame() {
		const data = gameData();
		if (!data) return;
		const annotations = await treeToAnnotations(
			data.initial_comment,
			data.initial_tags,
			data.tree,
		);
		const isPgn = props.format === "pgn";
		const isClipboard = props.format === "clipboard";
		const newGame = props.mode === "new" && createdId() === null;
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
		const data = gameData();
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
		await applyPaste(trimmed, "auto");
	}

	async function applyPaste(pgn: string, mode: PasteMode): Promise<void> {
		const data = gameData();
		if (!data) return;
		const annotations = await treeToAnnotations(
			data.initial_comment,
			data.initial_tags,
			data.tree,
		);
		let outcome;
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
			pushHistory();
			setGameData(structuredClone(outcome.data));
			setCurrentPath([]);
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
		setBoardResizeKey((k) => k + 1);
		saveMovesWidthPercent(movesWidth());
	}

	function handleKeyDown(e: KeyboardEvent) {
		if (
			showVariationSelector() ||
			showInsertDialog() ||
			showSaveDialog() ||
			editTarget() ||
			pendingPaste() ||
			showClearDialog() ||
			showEngineSettings() ||
			showBoardSettings() ||
			showUnsavedDialog()
		)
			return;

		if ((e.ctrlKey || e.metaKey) && !e.altKey) {
			const key = e.key.toLowerCase();
			if (key === "c") {
				e.preventDefault();
				void handleCopyGame();
				return;
			}
			if (key === "v") {
				e.preventDefault();
				void handlePasteGame();
				return;
			}
			if (key === "z") {
				e.preventDefault();
				if (e.shiftKey) {
					redo();
				} else {
					undo();
				}
				return;
			}
			if (key === "y") {
				e.preventDefault();
				redo();
				return;
			}
		}

		switch (e.key) {
			case "ArrowRight":
			case "j":
				e.preventDefault();
				goForward(false);
				break;
			case "ArrowLeft":
			case "k":
				e.preventDefault();
				goBackward();
				break;
			case "ArrowUp":
				e.preventDefault();
				goToStart();
				break;
			case "ArrowDown":
				e.preventDefault();
				goToEnd();
				break;
			case "Escape":
				closeContextMenu();
				closeClockMenu();
				break;
		}
	}

	function handleWheel(e: WheelEvent) {
		// Shift+wheel always advances moves, taking precedence over scrolling the
		// moves list.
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
			const mode = mouseWheelMode();
			if (mode === "none") return;
			goForward(mode === "mainline");
		} else if (e.deltaY < 0) {
			goBackward();
		}
	}

	onMount(() => {
		installCloseListener();
		onCleanup(() => {
			closeListenerDisposed = true;
			unlistenClose?.();
			unlistenClose = undefined;
		});
	});

	onMount(() => {
		window.addEventListener("keydown", handleKeyDown);
		window.addEventListener("mousemove", handleMouseMove);
		window.addEventListener("mouseup", endResize);
		onCleanup(() => {
			stopPlay();
			window.removeEventListener("keydown", handleKeyDown);
			window.removeEventListener("mousemove", handleMouseMove);
			window.removeEventListener("mouseup", endResize);
			const label = windowLabel();
			if (label) removeBoardState(label);
		});
	});

	return (
		<div
			class="game-viewer"
			classList={{ "game-viewer--resizing": isResizing() }}
		>
			<GameToolbar
				onSave={handleToolbarSave}
				onEditMetadata={openSaveDialog}
				isSaving={isSaving()}
				onUndo={undo}
				onRedo={redo}
				canUndo={canUndo()}
				canRedo={canRedo()}
				onCopyGame={handleCopyGame}
				onPasteGame={handlePasteGame}
				onClearAnnotations={() => setShowClearDialog(true)}
			/>
			<Show when={loading()}>
				<LoadingState class="loading-state--text" label="Loading game..." />
			</Show>
			<Show when={error()}>
				<StatusMessage variant="danger" class="game-viewer__error">
					{error()}
				</StatusMessage>
			</Show>
			<Show when={gameData() && !loading()}>
				<div class="game-viewer__content" ref={contentElement}>
					<div class="game-viewer__board-area" classList={{ "game-viewer__board-area--nav-hidden": !showNavButtons() }} onWheel={handleWheel}>
						<div class="game-viewer__board-wrap">
							<Chessboard
								fen={currentFen()}
								orientation={boardOrientation()}
								turnColor={currentTurnColor()}
								isCheck={currentIsCheck()}
								lastMove={currentLastMove()}
								legalMoves={currentLegalMoves()}
								drawingShapes={currentDrawingShapes()}
								showDrawingShapes={showDrawingShapes()}
								onUserMove={handleUserMove}
								onDrawingChange={handleDrawingChange}
								boardResizeKey={boardResizeKey()}
								boardResetKey={boardResetKey()}
								showDests={showDests()}
								draggable={draggable()}
								highlightLastMove={highlightLastMove()}
								highlightCheck={highlightCheck()}
							showCoordinates={showCoordinates()}
							animationDuration={animationDuration()}
							onPromotionNeeded={handlePromotionNeeded}
								moveUci={currentNode()?.uci ?? ""}
							/>
							<BoardViewToolbar
								showDrawingShapes={showDrawingShapes()}
								onToggleDrawingShapes={() =>
									setShowDrawingShapes((visible) => !visible)
								}
								onFlip={() =>
									setBoardOrientation((orientation) =>
										orientation === "white" ? "black" : "white",
									)
								}
								onOpenSettings={() => setShowBoardSettings(true)}
							/>
						</div>
						<Show when={showNavButtons()}>
							<MoveNavigator
								onGoToStart={goToStart}
								onGoBack={goBackward}
								onPlayPause={togglePlay}
								onGoForward={() => goForward()}
								onGoToEnd={goToEnd}
								canGoBack={canGoBack()}
								canGoForward={canGoForward()}
								isPlaying={isPlaying()}
							/>
						</Show>
					</div>
					<div class="game-viewer__divider" onMouseDown={startResize} />
					<div
						class="game-viewer__moves-area"
						style={{ width: `${movesWidth()}%` }}
						onWheel={handleWheel}
					>
						<div class="game-viewer__game-info">
							<div class="game-viewer__game-info-row1">
								<span class="game-viewer__players">
									{gameData()!.tags.white} ({gameData()!.tags.white_elo}) vs{" "}
									{gameData()!.tags.black} ({gameData()!.tags.black_elo})
								</span>
								<span class="game-viewer__result">
									{gameData()!.tags.result}
								</span>
							</div>
							<div class="game-viewer__game-info-row2">
								{gameData()!.tags.event}
								{gameData()!.tags.event && gameData()!.tags.date ? ", " : ""}
								{gameData()!.tags.date}
							</div>
						</div>
						<Show when={gameData()!.initial_comment}>
							<div class="game-viewer__initial-comment">
								{gameData()!.initial_comment}
							</div>
						</Show>
						<Show when={showClocks()}>
							<Clocks
								tree={gameData()!.tree}
								path={currentPath()}
								hidden={clocksHidden()}
								showSeconds={clocksShowSeconds()}
								showFractional={clocksShowFractional()}
								onContextMenu={(event) => {
									event.preventDefault();
									setClockMenu({ x: event.clientX, y: event.clientY });
								}}
							/>
						</Show>
						<MoveList
							tree={gameData()!.tree}
							currentPath={currentPath()}
							onJumpToPly={jumpToPly}
							onDoubleClick={(entry) => {
								setCurrentPath(entry.path);
								openMoveEditor(entry, "comment");
							}}
							onContextMenu={handleContextMenu}
							onDrawingContextMenu={handleDrawingContextMenu}
						/>
						<Show when={showEnginePane()}>
							<EvalPane
								tree={gameData()!.tree}
								currentPath={currentPath()}
								windowLabel={windowLabel()}
								fen={currentFen()}
								initialTags={gameData()!.initial_tags}
								engine={selectedEngine()}
								maxDepth={maxDepth()}
								stopAtMaxDepth={stopAtMaxDepth()}
								lines={lines()}
								onInfo={handleEngineInfo}
								onOpenSettings={() => setShowEngineSettings(true)}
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
								checked={clocksHidden()}
								onChange={(event) => {
									setClocksHidden(event.currentTarget.checked);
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
								checked={clocksShowSeconds()}
								onChange={(event) => {
									setClocksShowSeconds(event.currentTarget.checked);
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
								checked={clocksShowFractional()}
								onChange={(event) => {
									setClocksShowFractional(event.currentTarget.checked);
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
				<Show when={showVariationSelector() && currentNode()}>
					<VariationSelector
						children={currentNode()!.children}
						onSelect={selectVariation}
						onCancel={cancelVariationSelector}
					/>
				</Show>
				<Show when={showInsertDialog() && pendingInsertUci()}>
					<InsertMoveDialog
						uci={pendingInsertUci()!}
						canInsertVariation={currentVariationDepth() < MAX_VARIATION_DEPTH}
						onInsertAsMainline={confirmInsertAsMainline}
						onInsertAsVariation={confirmInsertAsVariation}
						onCancel={cancelInsertDialog}
					/>
				</Show>
				<Show when={showPromotionDialog()}>
					<PromotionDialog
						color={currentTurnColor()}
						destSquare={promotionTo()!}
						onSelect={handlePromotionSelect}
						onCancel={handlePromotionCancel}
					/>
				</Show>
				<Show when={pendingPaste()}>
					<PasteConflictDialog
						ply={pendingPaste()!.conflict.ply}
						bufferSan={pendingPaste()!.conflict.buffer_san}
						pastedSan={pendingPaste()!.conflict.pasted_san}
						canInsertVariation={pendingPaste()!.conflict.can_insert_variation}
						onInsertAsMainline={confirmPasteAsMainline}
						onInsertAsVariation={confirmPasteAsVariation}
						onCancel={cancelPasteDialog}
					/>
				</Show>
				<Show when={showSaveDialog()}>
					<SaveGameDialog
						dbPath={saveDbLabel()}
						gameId={props.mode === "new" ? (createdId() ?? 0) : gameId()}
						tags={gameData()!.tags}
						isNew={props.mode === "new" && createdId() === null}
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
						onClick={closeContextMenu}
					>
						<Show when={contextMenu()!.drawingsOnly}>
							<div
								class="game-viewer__context-menu-item"
								onClick={(e) => {
									e.stopPropagation();
									removeDrawings();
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
									e.stopPropagation();
									openCommentEditor();
								}}
							>
								<span class="game-viewer__context-menu-icon">
									<EditIcon size={14} />
								</span>
								Edit comment...
							</div>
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
									e.stopPropagation();
									removeComment();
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
									e.stopPropagation();
									openAnnotationEditor();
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
									e.stopPropagation();
									deleteVariation();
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
									e.stopPropagation();
									promoteVariation();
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
									e.stopPropagation();
									deleteFromHere();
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
						initialNags={editTarget()!.nags}
						activePane={editTarget()!.activePane}
						onSave={saveEdit}
						onCancel={cancelEdit}
					/>
				</Show>
				<Show when={showClearDialog()}>
					<ClearAnnotationsDialog
						onConfirm={handleClearAnnotations}
						onCancel={() => setShowClearDialog(false)}
					/>
				</Show>
				<Show when={showEngineSettings()}>
					<EngineSettingsModal
						engines={enginesList()}
						selectedIndex={selectedEngineIndex()}
						maxDepth={maxDepth()}
						stopAtMaxDepth={stopAtMaxDepth()}
						writeEvalPolicy={writeEvalPolicy()}
						lines={lines()}
						onSave={(payload) => {
							const restartAnalysis =
								payload.selectedIndex !== selectedEngineIndex() ||
								payload.maxDepth !== maxDepth() ||
								payload.stopAtMaxDepth !== stopAtMaxDepth() ||
								payload.lines !== lines();
							const policyChanged =
								payload.writeEvalPolicy !== writeEvalPolicy();
							const currentInfo = latestEngineInfo();
							resetEvalWriteCursor();
							setSelectedEngineIndex(payload.selectedIndex);
							setMaxDepth(payload.maxDepth);
							setStopAtMaxDepth(payload.stopAtMaxDepth);
							setWriteEvalPolicy(payload.writeEvalPolicy);
							setLines(payload.lines);
							if (!restartAnalysis && policyChanged && currentInfo) {
								handleEngineInfo(currentInfo);
							}
						}}
						onEngineConfigSaved={(engine, index) => {
							resetEvalWriteCursor();
							setEnginesList((prev) => {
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
				<BoardSettingsModal
					onClose={() => setShowBoardSettings(false)}
				/>
			</Show>
		</div>
	);
}
