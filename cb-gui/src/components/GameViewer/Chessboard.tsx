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

export function Chessboard(props: ChessboardProps) {
	let boardEl!: HTMLDivElement;
	let api: CgApi | null = null;
	let lastFen = "";
	let lastOrientation: ChessboardProps["orientation"] | undefined;
	let prevResizeKey: number | undefined;

	const afterCallback = (orig: Key, dest: Key) => {
		props.onUserMove(orig, dest);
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
			coordinates: true,
			autoCastle: true,
			highlight: {
				lastMove: true,
				check: true,
			},
			animation: {
				enabled: true,
				duration: animationDuration,
			},
			movable: {
				free: false,
				color: props.turnColor,
				dests: toDests(props.legalMoves),
				events: {
					after: afterCallback,
				},
			},
			draggable: {
				enabled: true,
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

		if (api) {
			if (resizeKey !== prevResizeKey) {
				prevResizeKey = resizeKey;
				api.redrawAll();
				lastFen = fen;
				return;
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
					movable: {
						free: false,
						color: turnColor,
						dests: toDests(legalMoves),
						events: {
							after: afterCallback,
						},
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
