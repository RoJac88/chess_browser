import type { DrawShape } from "solid-chessboard";
import {
	type Accessor,
	createContext,
	createMemo,
	createSignal,
	type JSX,
	type Setter,
	useContext,
} from "solid-js";
import { isClockTag } from "../lib/commentTags";
import {
	drawingShapesToTags,
	tagsToDrawingShapes,
} from "../lib/drawingAnnotations";
import { timeControlFromTags } from "../lib/timeControl";
import type {
	CommentTag,
	GameTreeNode,
	GameViewData,
	MoveResultDto,
	PositionInfoDto,
} from "../types";

export interface HistoryEntry {
	data: GameViewData;
	path: number[];
}

export interface CommentSelections {
	prose: boolean;
	clocks: boolean;
	drawings: boolean;
	eval: boolean;
	unknownTags: boolean;
	initialComments: boolean;
}

export interface ClearAnnotationsSelections {
	nags: boolean;
	variations: boolean;
	comments: CommentSelections;
}

export interface GameStoreValue {
	gameData: Accessor<GameViewData | null>;
	setGameData: Setter<GameViewData | null>;
	savedSnapshot: Accessor<string | null>;
	setSavedSnapshot: Setter<string | null>;
	currentPath: Accessor<number[]>;
	setCurrentPath: Setter<number[]>;
	loading: Accessor<boolean>;
	setLoading: Setter<boolean>;
	error: Accessor<string | null>;
	setError: Setter<string | null>;
	createdId: Accessor<number | null>;
	setCreatedId: Setter<number | null>;
	maxHistory: Accessor<number>;
	setMaxHistory: Setter<number>;

	currentNode: Accessor<GameTreeNode | null>;
	currentFen: Accessor<string>;
	currentTurnColor: Accessor<"white" | "black">;
	currentIsCheck: Accessor<boolean>;
	currentLegalMoves: Accessor<Record<string, string[]>>;
	currentDrawingTags: Accessor<CommentTag[]>;
	currentDrawingShapes: Accessor<DrawShape[]>;
	currentLastMove: Accessor<[string, string] | null>;
	canGoBack: Accessor<boolean>;
	canGoForward: Accessor<boolean>;
	currentVariationDepth: Accessor<number>;
	hasClocks: Accessor<boolean>;
	isDirty: Accessor<boolean>;
	canUndo: Accessor<boolean>;
	canRedo: Accessor<boolean>;
	editableGameSnapshot: (data: GameViewData) => string;

	undoStack: Accessor<HistoryEntry[]>;
	redoStack: Accessor<HistoryEntry[]>;

	pushHistory: () => void;
	undo: () => void;
	redo: () => void;

	goForward: () => void;
	goBackward: () => void;
	goToStart: () => void;
	goToEnd: () => void;
	jumpToPly: (path?: number[]) => void;

	getNodeAt: (tree: GameTreeNode, path: number[]) => GameTreeNode;
	insertMoveAsMainline: (uci: string, result: MoveResultDto) => void;
	insertMoveAsVariation: (uci: string, result: MoveResultDto) => void;
	setInitialPosition: (fen: string, info: PositionInfoDto) => void;
	handleDrawingChange: (shapes: DrawShape[]) => void;
	deleteVariation: (path: number[]) => void;
	promoteVariation: (path: number[]) => void;
	deleteFromHere: (path: number[]) => void;
	removeComment: (path: number[]) => void;
	removeDrawings: (path: number[]) => void;
	editInitialComment: (comment: string | null, tags: CommentTag[]) => void;
	saveEdit: (
		path: number[],
		result: { comment: string | null; tags: CommentTag[]; nags: number[] },
	) => void;
	handleClearAnnotations: (selections: ClearAnnotationsSelections) => void;
}

function editableGameSnapshot(data: GameViewData): string {
	return JSON.stringify({
		initial_fen: data.initial_fen,
		initial_comment: data.initial_comment,
		initial_tags: data.initial_tags,
		tree: data.tree,
		tags: data.tags,
	});
}

function getNodeAt(tree: GameTreeNode, path: number[]): GameTreeNode {
	let node = tree;
	for (const i of path) {
		node = node.children[i];
	}
	return node;
}

function variationBranch(
	path: number[],
): { parentPath: number[]; branchIndex: number } | null {
	for (let i = 0; i < path.length; i++) {
		if (path[i] > 0) {
			return { parentPath: path.slice(0, i), branchIndex: path[i] };
		}
	}
	return null;
}

const CLOCK_TAGS = new Set(["%clk", "%clkc", "%ct", "%emt"]);
const DRAWING_TAGS = new Set(["%csl", "%cal"]);
const EVAL_TAG = "%eval";

function clearTags(node: GameTreeNode, opts: CommentSelections) {
	node.tags = node.tags.filter(
		(tag) =>
			!(opts.clocks && CLOCK_TAGS.has(tag.key)) &&
			!(opts.drawings && DRAWING_TAGS.has(tag.key)) &&
			!(opts.eval && tag.key === EVAL_TAG) &&
			!(
				opts.unknownTags &&
				!CLOCK_TAGS.has(tag.key) &&
				!DRAWING_TAGS.has(tag.key) &&
				tag.key !== EVAL_TAG
			),
	);
}

function clearAnnotationsRecursive(
	node: GameTreeNode,
	opts: { nags: boolean; variations: boolean; comments: CommentSelections },
) {
	if (opts.nags) node.nags = [];
	if (opts.comments.prose) node.comment = null;
	clearTags(node, opts.comments);
	if (opts.variations && node.children.length > 1) {
		node.children = [node.children[0]];
	}
	for (const child of node.children) {
		clearAnnotationsRecursive(child, opts);
	}
}

const GameStoreContext = createContext<GameStoreValue>();

export function useGameStore(): GameStoreValue {
	const ctx = useContext(GameStoreContext);
	if (!ctx)
		throw new Error("useGameStore must be used within a GameStoreProvider");
	return ctx;
}

export function createGameStore(): GameStoreValue {
	const [gameData, setGameData] = createSignal<GameViewData | null>(null);
	const [savedSnapshot, setSavedSnapshot] = createSignal<string | null>(null);
	const [currentPath, setCurrentPath] = createSignal<number[]>([]);
	const [loading, setLoading] = createSignal(true);
	const [error, setError] = createSignal<string | null>(null);
	const [createdId, setCreatedId] = createSignal<number | null>(null);
	const [maxHistory, setMaxHistory] = createSignal(100);
	const [undoStack, setUndoStack] = createSignal<HistoryEntry[]>([]);
	const [redoStack, setRedoStack] = createSignal<HistoryEntry[]>([]);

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
	const currentVariationDepth = createMemo(
		() => currentPath().filter((i) => i > 0).length,
	);
	const hasClocks = createMemo(() => {
		const data = gameData();
		if (!data) return false;
		return (
			data.initial_tags.some((tag) => isClockTag(tag.key)) ||
			timeControlFromTags(data.tags.custom_tags) !== null ||
			hasClockAnnotations(data.tree)
		);
	});
	const isDirty = createMemo(() => {
		const data = gameData();
		const saved = savedSnapshot();
		return (
			data !== null && saved !== null && editableGameSnapshot(data) !== saved
		);
	});
	const canUndo = createMemo(() => undoStack().length > 0);
	const canRedo = createMemo(() => redoStack().length > 0);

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

	function goForward() {
		const node = currentNode();
		if (!node || node.children.length === 0) return;
		setCurrentPath((prev) => [...prev, 0]);
	}

	function goBackward() {
		const path = currentPath();
		if (path.length === 0) return;
		setCurrentPath(path.slice(0, -1));
	}

	function goToStart() {
		setCurrentPath([]);
	}

	function goToEnd() {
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
			setCurrentPath(path);
		}
	}

	function insertMoveAsMainline(uci: string, result: MoveResultDto) {
		const path = currentPath();
		pushHistory();
		setGameData((prev) => {
			if (!prev) return prev;
			const newTree = structuredClone(prev.tree);
			const parent = getNodeAt(newTree, path);
			const newNode: GameTreeNode = {
				fen: result.fen,
				turn_color: result.turn_color,
				is_check: result.is_check,
				is_checkmate: result.is_checkmate,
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
		setGameData((prev) => {
			if (!prev) return prev;
			const newTree = structuredClone(prev.tree);
			const parent = getNodeAt(newTree, path);
			parent.children.push({
				fen: result.fen,
				turn_color: result.turn_color,
				is_check: result.is_check,
				is_checkmate: result.is_checkmate,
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

	/** "Set up position": replaces the starting position and erases the
	 * whole tree (all moves, move annotations and variations). The initial
	 * comment/tags are kept. Undo restores the previous game state because
	 * the history snapshots the full GameViewData. */
	function setInitialPosition(fen: string, info: PositionInfoDto) {
		pushHistory();
		setGameData((prev) => {
			if (!prev) return prev;
			const root: GameTreeNode = {
				fen: info.fen,
				turn_color: info.turn_color,
				is_check: info.is_check,
				is_checkmate: info.is_checkmate,
				legal_moves: info.legal_moves,
				san: "",
				uci: "",
				nags: [],
				comment: null,
				tags: [],
				children: [],
			};
			return { ...prev, initial_fen: fen, tree: root };
		});
		setCurrentPath([]);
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

	function deleteVariation(path: number[]) {
		const branch = variationBranch(path);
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
	}

	function promoteVariation(path: number[]) {
		const branch = variationBranch(path);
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
	}

	function deleteFromHere(path: number[]) {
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
	}

	function removeComment(path: number[]) {
		pushHistory();
		setGameData((prev) => {
			if (!prev) return prev;
			const newTree = structuredClone(prev.tree);
			const node = getNodeAt(newTree, path);
			node.comment = null;
			node.tags = [];
			return { ...prev, tree: newTree };
		});
	}

	function removeDrawings(path: number[]) {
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
	}

	function editInitialComment(comment: string | null, tags: CommentTag[]) {
		pushHistory();
		setGameData((prev) => {
			if (!prev) return prev;
			const next = structuredClone(prev);
			next.initial_comment = comment;
			next.initial_tags = tags.map((tag) => ({ ...tag }));
			return next;
		});
	}

	function saveEdit(
		path: number[],
		result: { comment: string | null; tags: CommentTag[]; nags: number[] },
	) {
		pushHistory();
		setGameData((prev) => {
			if (!prev) return prev;
			const newTree = structuredClone(prev.tree);
			const node = getNodeAt(newTree, path);
			node.comment = result.comment;
			node.tags = result.tags;
			node.nags = result.nags;
			return { ...prev, tree: newTree };
		});
		setCurrentPath(path);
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
		)
			return;
		pushHistory();
		setGameData((prev) => {
			if (!prev) return prev;
			const newTree = structuredClone(prev.tree);
			clearAnnotationsRecursive(newTree, selections);
			const initialComment = comments.initialComments
				? null
				: prev.initial_comment;
			const initialTags = comments.initialComments ? [] : prev.initial_tags;
			return {
				...prev,
				tree: newTree,
				initial_comment: initialComment,
				initial_tags: initialTags,
			};
		});
	}

	return {
		gameData,
		setGameData,
		savedSnapshot,
		setSavedSnapshot,
		currentPath,
		setCurrentPath,
		loading,
		setLoading,
		error,
		setError,
		createdId,
		setCreatedId,
		maxHistory,
		setMaxHistory,
		currentNode,
		currentFen,
		currentTurnColor,
		currentIsCheck,
		currentLegalMoves,
		currentDrawingTags,
		currentDrawingShapes,
		currentLastMove,
		canGoBack,
		canGoForward,
		currentVariationDepth,
		hasClocks,
		isDirty,
		canUndo,
		canRedo,
		editableGameSnapshot,
		undoStack,
		redoStack,
		pushHistory,
		undo,
		redo,
		goForward,
		goBackward,
		goToStart,
		goToEnd,
		jumpToPly,
		getNodeAt,
		insertMoveAsMainline,
		insertMoveAsVariation,
		setInitialPosition,
		handleDrawingChange,
		deleteVariation,
		promoteVariation,
		deleteFromHere,
		removeComment,
		removeDrawings,
		editInitialComment,
		saveEdit,
		handleClearAnnotations,
	};
}

function hasClockAnnotations(tree: GameTreeNode): boolean {
	if (tree.tags.some((tag) => isClockTag(tag.key))) return true;
	for (const child of tree.children) {
		if (hasClockAnnotations(child)) return true;
	}
	return false;
}

export function GameStoreProvider(props: {
	store: GameStoreValue;
	children: JSX.Element;
}) {
	return (
		<GameStoreContext.Provider value={props.store}>
			{props.children}
		</GameStoreContext.Provider>
	);
}
