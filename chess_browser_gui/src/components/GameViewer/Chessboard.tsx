import {
	type BoardApi,
	type BoardConfig,
	type Dests,
	type DrawShape,
	type HeumasSuggester,
	Board as ScgBoard,
} from "solid-chessboard";
import { createEffect } from "solid-js";
import { createStore, reconcile } from "solid-js/store";
import { BOOK_HOVER_BRUSH } from "../../lib/boardOverlays";
import {
	createLegalMovesSuggester,
	createStrategicHeuristic,
} from "../../lib/heumas";
import { lookupReplies, prefetchReplies } from "../../lib/heumas/replyCache";
import "./Chessboard.css";

interface ChessboardProps {
	fen: string;
	orientation: "white" | "black";
	turnColor: "white" | "black";
	isCheck: boolean;
	lastMove: [string, string] | null;
	legalMoves: Record<string, string[]>;
	drawingShapes: DrawShape[];
	showDrawingShapes: boolean;
	/**
	 * Host-owned overlay arrows (previous move, engine suggestions): rendered
	 * beneath user drawings, unaffected by the drawings toggle and never fed
	 * back through onDrawingChange.
	 */
	overlayShapes?: DrawShape[];
	onUserMove: (from: string, to: string) => void;
	onDrawingChange: (shapes: DrawShape[]) => void;
	boardResetKey?: number;
	showDests?: boolean;
	draggable?: boolean;
	highlightLastMove?: boolean;
	highlightCheck?: boolean;
	showCoordinates?: boolean;
	onPromotionNeeded?: (from: string, to: string) => void;
	moveUci: string;
	animationDuration?: number;
	inputMode?: "cg" | "heumas";
}

function toDests(legalMoves: Record<string, string[]>): Dests {
	const map = new Map<string, string[]>();
	for (const [from, tos] of Object.entries(legalMoves)) {
		map.set(from, tos);
	}
	return map;
}

/**
 * Thin props→`BoardConfig` mapper over solid-chessboard.
 *
 * Notes on chessground parity:
 * - `movable.dests` is always passed; `showDests` only controls the markers
 *   (chessground treated missing dests as "move anywhere", which this app
 *   used for its `showDests: false` setting — moves stay host-validated).
 * - Promotion is intercepted by the component (`events.promotion`), which
 *   replaces chessground's `after` callback + pawn-detection dance.
 * - `moveUci` gives promoted moves a pawn-slide→role-swap animation natively;
 *   chessground needed an intermediate-FEN trick for that.
 */
export function Chessboard(props: ChessboardProps) {
	const DEFAULT_ANIMATION_DURATION = 150;
	let api: BoardApi | null = null;
	let prevResetKey: number | undefined;
	// Created once; reads props.legalMoves reactively on every call. Engine
	// intel (check flags, SEE losses) is prefetched per position by the
	// effect below and read synchronously at suggestion time.
	const heumasSuggester: HeumasSuggester = createLegalMovesSuggester(
		() => toDests(props.legalMoves),
		createStrategicHeuristic((fen) => lookupReplies(fen)),
	);
	const heumasActive = (): boolean => props.inputMode === "heumas";

	createEffect(() => {
		if (heumasActive()) prefetchReplies(props.fen);
	});

	const boardConfig = (): BoardConfig => ({
		fen: props.fen,
		orientation: props.orientation,
		turnColor: props.turnColor,
		check: props.isCheck ? props.turnColor : false,
		lastMove: props.lastMove ?? undefined,
		coordinates: props.showCoordinates ?? true,
		autoCastle: true,
		animation: {
			duration: props.animationDuration ?? DEFAULT_ANIMATION_DURATION,
		},
		highlight: {
			lastMove: props.highlightLastMove ?? true,
			check: props.highlightCheck ?? true,
		},
		movable: {
			free: false,
			color: props.turnColor,
			dests: toDests(props.legalMoves),
			showDests: props.showDests ?? true,
			// Only the movable hook drives onUserMove: the board also fires
			// events.move for user moves, and both firing would duplicate
			// the host's move insertion. Promotion moves fire events.promotion
			// exclusively.
			events: {
				after: (orig, dest) => {
					props.onUserMove(orig, dest);
				},
			},
		},
		draggable: {
			enabled: props.draggable ?? true,
			showGhost: true,
		},
		drawable: {
			enabled: true,
			shapes: props.showDrawingShapes ? props.drawingShapes : [],
			autoShapes: props.overlayShapes ?? [],
			onChange: (shapes) => props.onDrawingChange(shapes),
			// The book-hover brush is host-defined (not part of
			// solid-chessboard's table); its color is themed.
			brushes: {
				[BOOK_HOVER_BRUSH]: {
					color: "var(--scg-brush-book-hover)",
					lineWidth: 6,
				},
			},
		},
		events: {
			promotion: (orig, dest) => props.onPromotionNeeded?.(orig, dest),
		},
		moveUci: props.moveUci || undefined,
		inputMode: heumasActive() ? "heumas" : "cg",
		heumas: heumasActive() ? { suggest: heumasSuggester } : undefined,
	});

	const [config, setConfig] = createStore<BoardConfig>(boardConfig());
	createEffect(() => setConfig(reconcile(boardConfig())));

	// Re-sync the board to `props.fen` (e.g. after a cancelled promotion).
	createEffect(() => {
		const key = props.boardResetKey;
		if (key === undefined || key === prevResetKey) return;
		prevResetKey = key;
		api?.reset();
	});

	return (
		<div class="chessboard">
			<ScgBoard config={config} ref={(a) => (api = a)} />
		</div>
	);
}
