import type { DrawShape } from "solid-chessboard";
import type { EngineInfo } from "../commands";

/**
 * Host-driven overlay arrows for the board's `drawable.autoShapes` layer:
 * the previous-move arrow and the engine suggestion arrows. These are never
 * user-editable and never round-trip through the drawing tags (`%cal`/`%csl`).
 */

/** Brush names from solid-chessboard's brush table. */
export const LAST_MOVE_BRUSH = "lastMove";
export const ENGINE_BRUSH = "engine";
/**
 * Opening-book hover arrow, registered by the host via `drawable.brushes`
 * (unknown names become new brushes). The color comes from the
 * `--scg-brush-book-hover` theme variable.
 */
export const BOOK_HOVER_BRUSH = "bookHover";

/** At most three engine arrows are drawn (multipv rank order). */
export const MAX_ENGINE_ARROWS = 3;

/**
 * Opacity per engine arrow rank: the main line is the most visible and each
 * further suggestion fades. Applied as per-shape overrides on the dashed
 * engine brush.
 */
export const ENGINE_ARROW_OPACITY = [0.9, 0.55, 0.3] as const;

/**
 * Book-tab hover arrows sit well below the engine ramp: they must be
 * noticeable without ever competing with the engine's suggestions.
 */
export const BOOK_HOVER_ARROW_OPACITY = 0.35;

function isSquare(value: string): boolean {
	return /^[a-h][1-8]$/.test(value);
}

function uciShape(
	uci: string,
	brush: string,
	opacity?: number,
): DrawShape | null {
	if (uci.length < 4) return null;
	const orig = uci.substring(0, 2);
	const dest = uci.substring(2, 4);
	if (!isSquare(orig) || !isSquare(dest) || orig === dest) return null;
	return { orig, dest, brush, opacity };
}

/** The previous-move arrow: at most one per position, `null` at game start. */
export function lastMoveArrowShape(
	lastMove: [string, string] | null,
): DrawShape | null {
	if (!lastMove) return null;
	return uciShape(`${lastMove[0]}${lastMove[1]}`, LAST_MOVE_BRUSH);
}

/**
 * Engine suggestion arrows for the current position, ordered by multipv rank
 * with declining opacity. Empty unless the engine info belongs to
 * `currentFen` and is live (searching or paused).
 */
export function engineArrowShapes(
	info: EngineInfo | null,
	currentFen: string,
): DrawShape[] {
	if (!info || info.fen !== currentFen || info.status === "stopped") return [];
	const shapes: DrawShape[] = [];
	for (const line of info.lines) {
		if (shapes.length >= MAX_ENGINE_ARROWS) break;
		const uci = line.uciPv[0];
		if (!uci) continue;
		const shape = uciShape(
			uci,
			ENGINE_BRUSH,
			ENGINE_ARROW_OPACITY[shapes.length],
		);
		if (shape) shapes.push(shape);
	}
	return shapes;
}

/** The faded preview arrow for a hovered opening-book row, if any. */
export function bookHoverArrowShape(uci: string | null): DrawShape | null {
	if (!uci) return null;
	return uciShape(uci, BOOK_HOVER_BRUSH, BOOK_HOVER_ARROW_OPACITY);
}

export interface OverlayShapeInput {
	/** Squares of the move leading to the current position. */
	lastMove: [string, string] | null;
	/** How the previous move is highlighted on the board. */
	lastMoveHighlight: "squares" | "arrow";
	/** Latest engine analysis (multiPV lines in engine rank order). */
	engineInfo: EngineInfo | null;
	currentFen: string;
	showEngineArrows: boolean;
}

/** Composes the full autoShapes list: previous-move arrow, then engine arrows. */
export function composeOverlayShapes(input: OverlayShapeInput): DrawShape[] {
	const shapes: DrawShape[] = [];
	if (input.lastMoveHighlight === "arrow") {
		const arrow = lastMoveArrowShape(input.lastMove);
		if (arrow) shapes.push(arrow);
	}
	if (input.showEngineArrows) {
		shapes.push(...engineArrowShapes(input.engineInfo, input.currentFen));
	}
	return shapes;
}
