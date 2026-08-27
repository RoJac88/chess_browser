import { Chessground } from "@lichess-org/chessground";
import type { DrawShape } from "@lichess-org/chessground/draw";
import type { Dests, Key } from "@lichess-org/chessground/types";
import { createEffect, onCleanup, onMount } from "solid-js";
import "@lichess-org/chessground/assets/chessground.base.css";
import "@lichess-org/chessground/assets/chessground.brown.css";
import "@lichess-org/chessground/assets/chessground.cburnett.css";
import "./Chessboard.css";

type CgApi = ReturnType<typeof Chessground>;

interface ChessboardProps {
	fen: string;
	orientation: "white" | "black";
	turnColor: "white" | "black";
	isCheck: boolean;
	lastMove: [string, string] | null;
	legalMoves: Record<string, string[]>;
	drawingShapes: DrawShape[];
	showDrawingShapes: boolean;
	onUserMove: (from: string, to: string) => void;
	onDrawingChange: (shapes: DrawShape[]) => void;
	boardResizeKey?: number;
	boardResetKey?: number;
	showDests?: boolean;
	draggable?: boolean;
	highlightLastMove?: boolean;
	highlightCheck?: boolean;
	showCoordinates?: boolean;
	onPromotionNeeded?: (from: string, to: string) => void;
	moveUci: string;
	animationDuration?: number;
}

function toDests(legalMoves: Record<string, string[]>): Dests {
	const map = new Map<Key, Key[]>();
	for (const [from, tos] of Object.entries(legalMoves)) {
		map.set(
			from as Key,
			tos.map((t) => t as Key),
		);
	}
	return map;
}

function pieceAtSquare(fen: string, square: string): string | null {
	const boardPart = fen.split(" ")[0];
	const file = square.charCodeAt(0) - 97;
	const rank = parseInt(square[1], 10) - 1;
	const rankIndex = 7 - rank;
	let currentRank = 0;
	let currentFile = 0;
	for (const ch of boardPart) {
		if (ch === "/") {
			currentRank++;
			currentFile = 0;
			continue;
		}
		if (ch >= "1" && ch <= "8") {
			currentFile += parseInt(ch, 10);
			continue;
		}
		if (currentRank === rankIndex && currentFile === file) {
			return ch;
		}
		currentFile++;
	}
	return null;
}

function intermediatePromotionFen(fen: string, uci: string): string {
	const dest = uci.substring(2, 4);
	const activeColor = fen.split(" ")[1];
	const pawn = activeColor === "b" ? "P" : "p";
	const parts = fen.split(" ");
	const boardPart = parts[0];
	const destFile = dest.charCodeAt(0) - 97;
	const destRank = parseInt(dest[1], 10) - 1;
	const destRankIndex = 7 - destRank;
	const ranks = boardPart.split("/");
	const rank = ranks[destRankIndex];
	const squares: string[] = [];
	for (const ch of rank) {
		if (ch >= "1" && ch <= "8") {
			for (let i = 0; i < parseInt(ch, 10); i++) squares.push("1");
		} else {
			squares.push(ch);
		}
	}
	squares[destFile] = pawn;
	let compressed = "";
	let empty = 0;
	for (const sq of squares) {
		if (sq === "1") {
			empty++;
		} else {
			if (empty > 0) compressed += empty;
			compressed += sq;
			empty = 0;
		}
	}
	if (empty > 0) compressed += empty;
	ranks[destRankIndex] = compressed;
	parts[0] = ranks.join("/");
	return parts.join(" ");
}

export function Chessboard(props: ChessboardProps) {
	const DEFAULT_ANIMATION_DURATION = 150;
	let boardEl!: HTMLDivElement;
	let api: CgApi | null = null;
	let lastFen = "";
	let lastOrientation: ChessboardProps["orientation"] | undefined;
	let prevResizeKey: number | undefined;
	let prevResetKey: number | undefined;
	let lastAnimDuration: number | undefined;

	const afterCallback = (orig: Key, dest: Key) => {
		const piece = pieceAtSquare(props.fen, orig);
		const isPromotion =
			piece &&
			(piece === "P" || piece === "p") &&
			(dest[1] === "1" || dest[1] === "8");
		if (isPromotion && props.onPromotionNeeded) {
			props.onPromotionNeeded(orig, dest);
		} else {
			props.onUserMove(orig, dest);
		}
	};

	let promotionTimer: ReturnType<typeof setTimeout> | null = null;

	onMount(() => {
		const animDuration = props.animationDuration ?? DEFAULT_ANIMATION_DURATION;
		api = Chessground(boardEl, {
			fen: props.fen,
			orientation: props.orientation,
			turnColor: props.turnColor,
			check: props.isCheck,
			lastMove: props.lastMove
				? [props.lastMove[0] as Key, props.lastMove[1] as Key]
				: undefined,
			coordinates: props.showCoordinates ?? true,
			autoCastle: true,
			animation: { duration: animDuration },
			highlight: {
				lastMove: props.highlightLastMove ?? true,
				check: props.highlightCheck ?? true,
			},
			movable: {
				free: false,
				color: props.turnColor,
				dests:
					(props.showDests ?? true) ? toDests(props.legalMoves) : undefined,
				showDests: props.showDests ?? true,
				events: {
					after: afterCallback,
				},
			},
			draggable: {
				enabled: props.draggable ?? true,
				showGhost: true,
			},
			drawable: {
				enabled: true,
				// Keep the drawing layer mounted; visibility is controlled by its shapes.
				visible: true,
				shapes: props.drawingShapes,
				onChange: (shapes) => props.onDrawingChange(shapes),
			},
		});
		// Chessground's asynchronous setup can race the first reactive effect.
		// Set shapes explicitly after construction so loaded annotations render.
		api.setShapes(props.showDrawingShapes ? props.drawingShapes : []);
		prevResizeKey = props.boardResizeKey;
		lastOrientation = props.orientation;
		lastAnimDuration = animDuration;

		onCleanup(() => {
			if (promotionTimer !== null) {
				clearTimeout(promotionTimer);
				promotionTimer = null;
			}
			if (api) {
				api.destroy();
				api = null;
			}
		});
	});

	createEffect(() => {
		const fen = props.fen;
		const orientation = props.orientation;
		const turnColor = props.turnColor;
		const isCheck = props.isCheck;
		const lastMove = props.lastMove;
		const legalMoves = props.legalMoves;
		const drawingShapes = props.drawingShapes;
		const showDrawingShapes = props.showDrawingShapes;
		const resizeKey = props.boardResizeKey;
		const resetKey = props.boardResetKey;
		const showDests = props.showDests ?? true;
		const draggable = props.draggable ?? true;
		const highlightLastMove = props.highlightLastMove ?? true;
		const highlightCheck = props.highlightCheck ?? true;
		const showCoordinates = props.showCoordinates ?? true;
		const moveUci = props.moveUci;
		const animDuration = props.animationDuration ?? DEFAULT_ANIMATION_DURATION;

		if (promotionTimer !== null) {
			clearTimeout(promotionTimer);
			promotionTimer = null;
		}

		if (api) {
			if (resizeKey !== prevResizeKey) {
				prevResizeKey = resizeKey;
				api.redrawAll();
				lastFen = fen;
				return;
			}
			if (resetKey !== prevResetKey) {
				prevResetKey = resetKey;
				if (resetKey !== undefined) {
					api.set({ fen });
					lastFen = fen;
					return;
				}
			}
			if (fen !== lastFen || orientation !== lastOrientation) {
				const cgState = {
					fen,
					orientation,
					turnColor,
					check: isCheck,
					lastMove: lastMove
						? [lastMove[0] as Key, lastMove[1] as Key]
						: undefined,
					coordinates: showCoordinates,
					animation: { duration: animDuration },
					highlight: {
						lastMove: highlightLastMove,
						check: highlightCheck,
					},
					movable: {
						free: false,
						color: turnColor,
						dests: showDests ? toDests(legalMoves) : undefined,
						showDests,
						events: {
							after: afterCallback,
						},
					},
					draggable: {
						enabled: draggable,
						showGhost: true,
					},
				};
				const isPromotion =
					moveUci && moveUci.length === 5 && "qrbn".includes(moveUci[4]);
				if (isPromotion) {
					const intermediate = intermediatePromotionFen(fen, moveUci);
					api.set({ ...cgState, fen: intermediate });
					promotionTimer = setTimeout(() => {
						if (api) {
							api.set(cgState);
						}
						promotionTimer = null;
					}, animDuration);
				} else {
					api.set(cgState);
				}
				lastFen = fen;
				lastOrientation = orientation;
			}
			if (animDuration !== lastAnimDuration) {
				api.set({ animation: { duration: animDuration } });
				lastAnimDuration = animDuration;
			}
			// api.set({ fen }) clears drawable.shapes, so this must be last.
			api.setShapes(showDrawingShapes ? drawingShapes : []);
		}
	});

	return <div ref={boardEl} class="chessboard" />;
}
