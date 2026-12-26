import type { DrawShape } from "solid-chessboard";
import {
	type Accessor,
	batch,
	createContext,
	createMemo,
	createSignal,
	type JSX,
	type Setter,
	useContext,
} from "solid-js";
import type {
	CommentTag,
	GameTreeNode,
	GameViewData,
	MoveResultDto,
	OpeningName,
	PositionInfoDto,
} from "../commands";
import { INITIAL_FEN } from "../lib/chess/fen";
import { isClockTag } from "../lib/commentTags";
import {
	drawingShapesToTags,
	tagsToDrawingShapes,
} from "../lib/drawingAnnotations";
import { mainlineOpening, openingAlongPath } from "../lib/openings";
import { timeControlFromTags } from "../lib/timeControl";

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
	/** True while the game is read-only (e.g. under engine analysis): every
	 * editing operation below is a no-op. Navigation stays available. */
	locked: Accessor<boolean>;
	setLocked: Setter<boolean>;

	currentNode: Accessor<GameTreeNode | null>;
	currentFen: Accessor<string>;
	currentTurnColor: Accessor<"white" | "black">;
	currentIsCheck: Accessor<boolean>;
	currentLegalMoves: Accessor<Record<string, string[]>>;
	currentDrawingTags: Accessor<CommentTag[]>;
	currentDrawingShapes: Accessor<DrawShape[]>;
	currentLastMove: Accessor<[string, string] | null>;
	/** The opening of the current position: the last named position on the
	 * path to it, or `null` before the first one. */
	currentOpening: Accessor<OpeningName | null>;
	/** The game's own opening, named by its main line. */
	gameOpening: Accessor<OpeningName | null>;
	canGoBack: Accessor<boolean>;
	canGoForward: Accessor<boolean>;
	currentVariationDepth: Accessor<number>;
	hasClocks: Accessor<boolean>;
	isDirty: Accessor<boolean>;
	canUndo: Accessor<boolean>;
	canRedo: Accessor<boolean>;
	editableGameSnapshot: (data: GameViewData) => string;

	pushHistory: () => void;
	undo: () => void;
	redo: () => void;
	clearHistory: () => void;

	getNodeAt: (tree: GameTreeNode, path: number[]) => GameTreeNode | null;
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

function getNodeAt(tree: GameTreeNode, path: number[]): GameTreeNode | null {
	let node: GameTreeNode | undefined = tree;
	for (const i of path) {
		node = node?.children[i];
		if (!node) return null;
	}
	return node;
}

function variationBranch(
	path: number[],
): { parentPath: number[]; branchIndex: number } | null {
	// Deepest branch first: acting on a move inside a nested variation must
	// affect only the innermost branch containing it, not an outer one.
	for (let i = path.length - 1; i >= 0; i--) {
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
	const [locked, setLocked] = createSignal(false);
	/** Wraps an editing operation so it does nothing while locked. */
	const editing =
		<A extends unknown[]>(fn: (...args: A) => void) =>
		(...args: A) => {
			if (!locked()) fn(...args);
		};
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
	const currentOpening = createMemo(() => {
		const data = gameData();
		return data ? openingAlongPath(data.tree, currentPath()) : null;
	});
	const gameOpening = createMemo(() => {
		const data = gameData();
		return data ? mainlineOpening(data.tree) : null;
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
		batch(() => {
			setUndoStack((prev) => prev.slice(0, -1));
			setRedoStack((prev) => [
				...prev,
				{ data: structuredClone(current), path: currentPath() },
			]);
			setCurrentPath(entry.path);
			setGameData(structuredClone(entry.data));
		});
	}

	function redo() {
		const stack = redoStack();
		const entry = stack[stack.length - 1];
		const current = gameData();
		if (!entry || !current) return;
		batch(() => {
			setRedoStack((prev) => prev.slice(0, -1));
			setUndoStack((prev) => [
				...prev.slice(-(maxHistory() - 1)),
				{ data: structuredClone(current), path: currentPath() },
			]);
			setCurrentPath(entry.path);
			setGameData(structuredClone(entry.data));
		});
	}

	/**
	 * Drops undo/redo history. Used when the viewer loads a different game
	 * in the same window so undo can never resurrect the previous game.
	 */
	function clearHistory() {
		setUndoStack([]);
		setRedoStack([]);
	}

	function buildNode(uci: string, result: MoveResultDto): GameTreeNode {
		return {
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
			opening: result.opening,
		};
	}

	function insertMove(
		uci: string,
		result: MoveResultDto,
		placement: "mainline" | "variation",
	) {
		const path = currentPath();
		const varIndex =
			placement === "variation"
				? gameData()
					? (getNodeAt(gameData()!.tree, path)?.children.length ?? 0)
					: 0
				: 0;
		pushHistory();
		setGameData((prev) => {
			if (!prev) return prev;
			const newTree = structuredClone(prev.tree);
			const parent = getNodeAt(newTree, path);
			if (!parent) return prev;
			const newNode = buildNode(uci, result);
			if (placement === "mainline")
				parent.children = [newNode, ...parent.children];
			else parent.children.push(newNode);
			return { ...prev, tree: newTree };
		});
		setCurrentPath([...path, placement === "variation" ? varIndex : 0]);
	}

	function insertMoveAsMainline(uci: string, result: MoveResultDto) {
		insertMove(uci, result, "mainline");
	}

	function insertMoveAsVariation(uci: string, result: MoveResultDto) {
		insertMove(uci, result, "variation");
	}

	/** "Set up position": replaces the starting position and erases the
	 * whole tree (all moves, move annotations and variations). The initial
	 * comment/tags are kept. A strict Chess960 start (other than the
	 * standard one, which needs no header) upserts an editable
	 * `Variant "Chess960"` draft tag; any other position removes a
	 * previously auto-added one (other Variant values are left alone).
	 * Undo restores the previous game state because the history snapshots
	 * the full GameViewData. */
	function setInitialPosition(fen: string, info: PositionInfoDto) {
		pushHistory();
		// Reset the path first (batched below with the tree swap) so memos
		// never observe the new empty tree through the old deep path.
		batch(() => {
			setCurrentPath([]);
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
					opening: info.opening,
				};
				const customTags: [string, string][] = [
					...(prev.tags.custom_tags ?? []),
				];
				const variantIndex = customTags.findIndex(
					([name]) => name === "Variant",
				);
				if (info.is_chess960_start && fen !== INITIAL_FEN) {
					if (variantIndex === -1) customTags.push(["Variant", "Chess960"]);
					else customTags[variantIndex] = ["Variant", "Chess960"];
				} else if (
					variantIndex !== -1 &&
					customTags[variantIndex][1] === "Chess960"
				) {
					customTags.splice(variantIndex, 1);
				}
				return {
					...prev,
					initial_fen: fen,
					tree: root,
					tags: { ...prev.tags, custom_tags: customTags },
				};
			});
		});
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
			else {
				const node = getNodeAt(next.tree, path);
				if (!node) return prev;
				node.tags = nextTags;
			}
			return next;
		});
	}

	function mutateParent(
		path: number[],
		mutate: (parent: GameTreeNode, index: number) => void,
		nextPath: (parentPath: number[], index: number) => number[],
	) {
		if (path.length === 0) return;
		const parentPath = path.slice(0, -1);
		const index = path[path.length - 1];
		// Validate against the live tree before recording history so a
		// stale or out-of-bounds path leaves history, tree and path
		// untouched.
		const live = gameData();
		const liveParent = live ? getNodeAt(live.tree, parentPath) : null;
		if (
			!liveParent ||
			!Number.isInteger(index) ||
			index < 0 ||
			index >= liveParent.children.length
		) {
			return;
		}
		pushHistory();
		let applied = false;
		setGameData((prev) => {
			if (!prev) return prev;
			const newTree = structuredClone(prev.tree);
			const parent = getNodeAt(newTree, parentPath);
			if (
				!parent ||
				!Number.isInteger(index) ||
				index < 0 ||
				index >= parent.children.length
			) {
				return prev;
			}
			mutate(parent, index);
			applied = true;
			return { ...prev, tree: newTree };
		});
		if (applied) setCurrentPath(nextPath(parentPath, index));
		else setUndoStack((prev) => prev.slice(0, -1));
	}

	function deleteVariation(path: number[]) {
		const branch = variationBranch(path);
		if (!branch) return;
		mutateParent(
			[...branch.parentPath, branch.branchIndex],
			(parent, index) => parent.children.splice(index, 1),
			(parentPath) => parentPath,
		);
	}

	function promoteVariation(path: number[]) {
		const branch = variationBranch(path);
		if (!branch) return;
		mutateParent(
			[...branch.parentPath, branch.branchIndex],
			(parent, index) => {
				const [promoted] = parent.children.splice(index, 1);
				// Bounds-checked by mutateParent; never insert undefined into
				// the tree (that poisoned move cycling until reopen).
				if (promoted === undefined) return;
				parent.children.unshift(promoted);
			},
			(parentPath) => [...parentPath, 0],
		);
	}

	function deleteFromHere(path: number[]) {
		mutateParent(
			path,
			(parent, index) => parent.children.splice(index, 1),
			(parentPath) => parentPath,
		);
	}

	/** Mutates the tree node at `path` inside a fresh tree clone. Records undo
	 * history; the current path is left untouched unless the caller changes it. */
	function mutateNode(path: number[], mutate: (node: GameTreeNode) => void) {
		// Validate before recording history so a stale path (e.g. a menu
		// entry captured before the tree changed) is a clean no-op.
		const live = gameData();
		if (!live || !getNodeAt(live.tree, path)) return;
		pushHistory();
		setGameData((prev) => {
			if (!prev) return prev;
			const newTree = structuredClone(prev.tree);
			const node = getNodeAt(newTree, path);
			if (!node) return prev;
			mutate(node);
			return { ...prev, tree: newTree };
		});
	}

	function removeComment(path: number[]) {
		mutateNode(path, (node) => {
			node.comment = null;
			node.tags = [];
		});
	}

	function removeDrawings(path: number[]) {
		mutateNode(path, (node) => {
			node.tags = node.tags.filter(
				(tag) => tag.key !== "%csl" && tag.key !== "%cal",
			);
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
		mutateNode(path, (node) => {
			node.comment = result.comment;
			node.tags = result.tags;
			node.nags = result.nags;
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
		locked,
		setLocked,
		currentNode,
		currentFen,
		currentTurnColor,
		currentIsCheck,
		currentLegalMoves,
		currentDrawingTags,
		currentDrawingShapes,
		currentLastMove,
		currentOpening,
		gameOpening,
		canGoBack,
		canGoForward,
		currentVariationDepth,
		hasClocks,
		isDirty,
		canUndo,
		canRedo,
		editableGameSnapshot,
		pushHistory,
		undo: editing(undo),
		redo: editing(redo),
		clearHistory,
		getNodeAt,
		insertMoveAsMainline: editing(insertMoveAsMainline),
		insertMoveAsVariation: editing(insertMoveAsVariation),
		setInitialPosition: editing(setInitialPosition),
		handleDrawingChange: editing(handleDrawingChange),
		deleteVariation: editing(deleteVariation),
		promoteVariation: editing(promoteVariation),
		deleteFromHere: editing(deleteFromHere),
		removeComment: editing(removeComment),
		removeDrawings: editing(removeDrawings),
		editInitialComment: editing(editInitialComment),
		saveEdit: editing(saveEdit),
		handleClearAnnotations: editing(handleClearAnnotations),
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
