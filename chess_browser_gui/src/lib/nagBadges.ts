import type { DrawShape } from "solid-chessboard";
import { GLYPH_PATHS, glyphFill } from "./nagRegistry";

/**
 * NAG badges on the board, mirroring lichess's analysis move annotations
 * (lila ui/analyse/src/autoShape.ts): the current move's NAGs render as SVG
 * glyphs stacked along the destination square's top edge, fed into
 * solid-chessboard's `drawable.autoShapes` layer as `customSvg` shapes.
 *
 * Badge artwork: glyph path data is taken verbatim from lila's `glyphToSvg`
 * (lila is GPL-3.0) — circles authored in a 0–100 box with white glyph paths.
 * Background colors use the app's `--color-nag-*` CSS custom properties (with
 * lila's hexes as inline fallbacks) for the six move-quality NAGs, and lila's
 * per-glyph default colors for the remaining annotation NAGs. Only NAGs
 * offered by the edit-annotations dialog (the symbol-bearing ones) map to a
 * badge; anything else is skipped.
 */

/** Maximum number of badges stacked on one square (lila parity). */
export const MAX_NAG_BADGES = 4;

function isSquare(value: string): boolean {
	return /^[a-h][1-8]$/.test(value);
}

/**
 * The square carrying the badges: normally the move's UCI destination, but
 * castling anchors the king's conventional landing square — Chess960-style
 * UCI targets the rook square (the king "captures" its own rook), which is
 * not the square the king visually lands on.
 */
function badgeSquare(san: string, uci: string): string | null {
	const to = uci.slice(2, 4);
	if (!isSquare(to)) return null;
	if (san.startsWith("O-O")) {
		const white = to[1] === "1";
		if (san.startsWith("O-O-O")) return white ? "c1" : "c8";
		return white ? "g1" : "g8";
	}
	return to;
}

/**
 * Stack position within a square's 0–100 local box (chessground's custom-svg
 * convention): pinned to the top edge, fanning right-to-left from the top
 * right corner.
 */
function glyphStackToPx(stack: number): { x: number; y: number } {
	return {
		x: 71 - (stack % MAX_NAG_BADGES) * 28,
		y: -12,
	};
}

/**
 * Wraps a circle + glyph path into a badge fragment. The circle's fill goes
 * through an inline style because SVG presentation attributes cannot hold
 * `var()` references. The shared `id="a"` drop-shadow filter is duplicated
 * per badge; the definitions are identical, so browsers resolving `url(#a)`
 * to the first instance render correctly.
 */
function composeGlyph(fill: string, path: string): (stack: number) => string {
	return (stack: number) => {
		const { x, y } = glyphStackToPx(stack);
		return `<defs><filter id="a"><feDropShadow dx="4" dy="7" flood-opacity=".5" stdDeviation="5"/></filter></defs><g transform="matrix(.4 0 0 .4 ${x} ${y})"><circle cx="50" cy="50" r="50" style="fill:${fill}" filter="url(#a)"/>${path}</g>`;
	};
}

export interface AnnotatedMove {
	san: string;
	uci: string;
	nags: number[];
}

/**
 * Badge shapes for the move leading to the current position. Badges stack
 * right-to-left from the destination square's top-right corner; the first
 * NAG lands top-right and paints last (on top of the stack).
 */
export function nagBadgeShapes(
	move: AnnotatedMove | null | undefined,
): DrawShape[] {
	if (!move?.uci || move.nags.length === 0) return [];
	const square = badgeSquare(move.san, move.uci);
	if (!square) return [];
	const shapes: DrawShape[] = [];
	for (const nag of move.nags) {
		if (shapes.length >= MAX_NAG_BADGES) break;
		const path = GLYPH_PATHS[nag];
		if (path === undefined) continue;
		shapes.push({
			orig: square,
			customSvg: composeGlyph(glyphFill(nag) ?? "#000", path)(shapes.length),
		});
	}
	// Right-most (first) badge paints last so it sits atop the overlapping
	// stack, matching lila's render-order fix.
	return shapes.reverse();
}
