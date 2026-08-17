import { Chessground } from "@lichess-org/chessground";
import type { DrawShape } from "@lichess-org/chessground/draw";
import type { Dests, Key } from "@lichess-org/chessground/types";
import { createEffect, onCleanup, onMount } from "solid-js";
import "@lichess-org/chessground/assets/chessground.base.css";
import "@lichess-org/chessground/assets/chessground.brown.css";
import "@lichess-org/chessground/assets/chessground.cburnett.css";
import { getConfig } from "../../commands";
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
	const rank = parseInt(square[1]) - 1;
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
			currentFile += parseInt(ch);
			continue;
		}
		if (currentRank === rankIndex && currentFile === file) {
			return ch;
		}
		currentFile++;
	}
	return null;
}

export function Chessboard(props: ChessboardProps) {
	let boardEl!: HTMLDivElement;
	let api: CgApi | null = null;
	let lastFen = "";
	let lastOrientation: ChessboardProps["orientation"] | undefined;
	let prevResizeKey: number | undefined;
	let prevResetKey: number | undefined;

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

	const DEFAULT_ANIMATION_DURATION = 150;

	onMount(async () => {
		let animationDuration = DEFAULT_ANIMATION_DURATION;
		try {
			const config = await getConfig();
			if (
				config.boardAnimationDuration != null &&
				config.boardAnimationDuration > 0
			) {
				animationDuration = config.boardAnimationDuration;
			}
		} catch {
			// use default
		}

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
			highlight: {
				lastMove: props.highlightLastMove ?? true,
				check: props.highlightCheck ?? true,
			},
			animation: {
				enabled: true,
				duration: animationDuration,
			},
			movable: {
				free: false,
				color: props.turnColor,
				dests: (props.showDests ?? true) ? toDests(props.legalMoves) : undefined,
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

		onCleanup(() => {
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
				api.set({
					fen,
					orientation,
					turnColor,
					check: isCheck,
					lastMove: lastMove
						? [lastMove[0] as Key, lastMove[1] as Key]
						: undefined,
					coordinates: showCoordinates,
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
				});
				lastFen = fen;
				lastOrientation = orientation;
			}
			// api.set({ fen }) clears drawable.shapes, so this must be last.
			api.setShapes(showDrawingShapes ? drawingShapes : []);
		}
	});

	return <div ref={boardEl} class="chessboard" />;
}
