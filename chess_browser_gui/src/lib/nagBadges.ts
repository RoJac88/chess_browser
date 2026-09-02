import type { DrawShape } from "solid-chessboard";
import { nagQuality } from "../components/GameViewer/nagQuality";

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

// lila's badge colors for the six move-quality NAGs; used as the inline
// fallback under the app's themed `--color-nag-<quality>` variables.
const QUALITY_FALLBACK_FILLS: Record<number, string> = {
	1: "#22ac38",
	2: "#e69f00",
	3: "#168226",
	4: "#df5353",
	5: "#ea45d8",
	6: "#56b4e9",
};

// Non-quality annotation NAGs have no themed variable; keep lila's
// per-glyph default colors.
const DEFAULT_FILLS: Record<number, string> = {
	7: "#a04048",
	10: "#82c2ef",
	13: "#f5918f",
	14: "#999999",
	15: "#555555",
	16: "#aaaaaa",
	17: "#444444",
	18: "#bbbbbb",
	19: "#333333",
};

const GOOD_PATH =
	'<path fill="#fff" d="M54.967 62.349h-9.75l-2.049-39.083h13.847zM43.004 76.032q0-3.77 2.049-5.244 2.048-1.557 4.998-1.557 2.867 0 4.916 1.557 2.048 1.475 2.048 5.244 0 3.605-2.048 5.244-2.049 1.556-4.916 1.556-2.95 0-4.998-1.556-2.049-1.64-2.049-5.244z" vector-effect="non-scaling-stroke"/>';
const MISTAKE_PATH =
	'<path fill="#fff" d="M40.436 60.851q0-4.66 1.957-7.83 1.958-3.17 6.712-6.619 4.195-2.983 5.967-5.127 1.864-2.237 1.864-5.22 0-2.983-2.237-4.475-2.144-1.585-6.06-1.585-3.915 0-7.737 1.212t-7.83 3.263l-4.941-9.975q4.568-2.517 9.881-4.101 5.314-1.585 11.653-1.585 9.695 0 15.008 4.661 5.407 4.661 5.407 11.839 0 3.822-1.212 6.619-1.212 2.796-3.635 5.22-2.424 2.33-6.06 5.034-2.703 1.958-4.195 3.356-1.491 1.398-2.05 2.703-.467 1.305-.467 3.263v2.703H40.436zm-1.492 18.924q0-4.288 2.33-5.966 2.331-1.771 5.687-1.771 3.263 0 5.594 1.771 2.33 1.678 2.33 5.966 0 4.102-2.33 5.966-2.331 1.772-5.594 1.772-3.356 0-5.686-1.772-2.33-1.864-2.33-5.966z"/>';
const BRILLIANT_PATH =
	'<path fill="#fff" d="M71.967 62.349h-9.75l-2.049-39.083h13.847zM60.004 76.032q0-3.77 2.049-5.244 2.048-1.557 4.998-1.557 2.867 0 4.916 1.557 2.048 1.475 2.048 5.244 0 3.605-2.048 5.244-2.049 1.556-4.916 1.556-2.95 0-4.998-1.556-2.049-1.64-2.049-5.244zM37.967 62.349h-9.75l-2.049-39.083h13.847zM26.004 76.032q0-3.77 2.049-5.244 2.048-1.557 4.998-1.557 2.867 0 4.916 1.557 2.048 1.475 2.048 5.244 0 3.605-2.048 5.244-2.049 1.556-4.916 1.556-2.95 0-4.998-1.556-2.049-1.64-2.049-5.244z" vector-effect="non-scaling-stroke"/>';
const BLUNDER_PATH =
	'<path fill="#fff" d="M31.8 22.22c-3.675 0-7.052.46-10.132 1.38-3.08.918-5.945 2.106-8.593 3.565l4.298 8.674c2.323-1.189 4.592-2.136 6.808-2.838a22.138 22.138 0 0 1 6.728-1.053c2.27 0 4.025.46 5.268 1.378 1.297.865 1.946 2.16 1.946 3.89s-.541 3.242-1.622 4.539c-1.027 1.243-2.756 2.73-5.188 4.458-2.756 2-4.7 3.918-5.836 5.755-1.134 1.837-1.702 4.107-1.702 6.808v2.92h10.457v-2.35c0-1.135.135-2.082.406-2.839.324-.756.918-1.54 1.783-2.35.864-.81 2.079-1.784 3.646-2.918 2.107-1.568 3.863-3.026 5.268-4.376 1.405-1.405 2.46-2.92 3.162-4.541.703-1.621 1.054-3.54 1.054-5.755 0-4.161-1.568-7.592-4.702-10.294-3.08-2.702-7.43-4.052-13.05-4.052zm38.664 0c-3.675 0-7.053.46-10.133 1.38-3.08.918-5.944 2.106-8.591 3.565l4.295 8.674c2.324-1.189 4.593-2.136 6.808-2.838a22.138 22.138 0 0 1 6.728-1.053c2.27 0 4.026.46 5.269 1.378 1.297.865 1.946 2.16 1.946 3.89s-.54 3.242-1.62 4.539c-1.027 1.243-2.757 2.73-5.189 4.458-2.756 2-4.7 3.918-5.835 5.755-1.135 1.837-1.703 4.107-1.703 6.808v2.92h10.457v-2.35c0-1.135.134-2.082.404-2.839.324-.756.918-1.54 1.783-2.35.865-.81 2.081-1.784 3.648-2.918 2.108-1.568 3.864-3.026 5.269-4.376 1.405-1.405 2.46-2.92 3.162-4.541.702-1.621 1.053-3.54 1.053-5.755 0-4.161-1.567-7.592-4.702-10.294-3.08-2.702-7.43-4.052-13.05-4.052zM29.449 68.504c-1.945 0-3.593.513-4.944 1.54-1.351.973-2.027 2.703-2.027 5.188 0 2.378.676 4.108 2.027 5.188 1.35 1.027 3 1.54 4.944 1.54 1.892 0 3.512-.513 4.863-1.54 1.35-1.08 2.026-2.81 2.026-5.188 0-2.485-.675-4.215-2.026-5.188-1.351-1.027-2.971-1.54-4.863-1.54zm38.663 0c-1.945 0-3.592.513-4.943 1.54-1.35.973-2.026 2.703-2.026 5.188 0 2.378.675 4.108 2.026 5.188 1.351 1.027 2.998 1.54 4.943 1.54 1.891 0 3.513-.513 4.864-1.54 1.351-1.08 2.027-2.81 2.027-5.188 0-2.485-.676-4.215-2.027-5.188-1.35-1.027-2.973-1.54-4.864-1.54z"/>';
const INTERESTING_PATH =
	'<path fill="#fff" d="M60.823 58.9q0-4.098 1.72-6.883 1.721-2.786 5.9-5.818 3.687-2.622 5.243-4.506 1.64-1.966 1.64-4.588t-1.967-3.933q-1.885-1.393-5.326-1.393t-6.8 1.065q-3.36 1.065-6.883 2.868l-4.343-8.767q4.015-2.212 8.685-3.605 4.67-1.393 10.242-1.393 8.521 0 13.192 4.097 4.752 4.096 4.752 10.405 0 3.36-1.065 5.818-1.066 2.458-3.196 4.588-2.13 2.048-5.326 4.424-2.376 1.72-3.687 2.95-1.31 1.229-1.802 2.376-.41 1.147-.41 2.868v2.376h-10.57zm-1.311 16.632q0-3.77 2.048-5.244 2.049-1.557 4.998-1.557 2.868 0 4.916 1.557 2.049 1.475 2.049 5.244 0 3.605-2.049 5.244-2.048 1.556-4.916 1.556-2.95 0-4.998-1.556-2.048-1.64-2.048-5.244zM36.967 61.849h-9.75l-2.049-39.083h13.847zM25.004 75.532q0-3.77 2.049-5.244 2.048-1.557 4.998-1.557 2.867 0 4.916 1.557 2.048 1.475 2.048 5.244 0 3.605-2.048 5.244-2.049 1.556-4.916 1.556-2.95 0-4.998-1.556-2.049-1.64-2.049-5.244z" vector-effect="non-scaling-stroke"/>';
const INACCURACY_PATH =
	'<path fill="#fff" d="M37.734 21.947c-3.714 0-7.128.464-10.242 1.393-3.113.928-6.009 2.13-8.685 3.605l4.343 8.766c2.35-1.202 4.644-2.157 6.883-2.867a22.366 22.366 0 0 1 6.799-1.065c2.294 0 4.07.464 5.326 1.393 1.311.874 1.967 2.186 1.967 3.933 0 1.748-.546 3.277-1.639 4.588-1.038 1.257-2.786 2.758-5.244 4.506-2.786 2.021-4.751 3.961-5.898 5.819-1.147 1.857-1.721 4.15-1.721 6.88v2.952h10.568v-2.377c0-1.147.137-2.103.41-2.868.328-.764.93-1.557 1.803-2.376.874-.82 2.104-1.803 3.688-2.95 2.13-1.584 3.906-3.058 5.326-4.424 1.42-1.42 2.485-2.95 3.195-4.59.71-1.638 1.065-3.576 1.065-5.816 0-4.206-1.584-7.675-4.752-10.406-3.114-2.731-7.51-4.096-13.192-4.096zm24.745.819 2.048 39.084h9.75l2.047-39.084zM35.357 68.73c-1.966 0-3.632.52-4.998 1.557-1.365.983-2.047 2.732-2.047 5.244 0 2.404.682 4.152 2.047 5.244 1.366 1.038 3.032 1.557 4.998 1.557 1.912 0 3.55-.519 4.916-1.557 1.366-1.092 2.05-2.84 2.05-5.244 0-2.512-.684-4.26-2.05-5.244-1.365-1.038-3.004-1.557-4.916-1.557zm34.004 0c-1.966 0-3.632.52-4.998 1.557-1.365.983-2.049 2.732-2.049 5.244 0 2.404.684 4.152 2.05 5.244 1.365 1.038 3.03 1.557 4.997 1.557 1.912 0 3.55-.519 4.916-1.557 1.366-1.092 2.047-2.84 2.047-5.244 0-2.512-.681-4.26-2.047-5.244-1.365-1.038-3.004-1.557-4.916-1.557z"/>';
const ONLY_MOVE_PATH =
	'<path stroke="#fff" stroke-width="7" fill="none" d="M30,30 H70 V70 H30 z"/>';
const EQUAL_PATH =
	'<path stroke="#fff" stroke-width="7" fill="none" d="M 27,40 h 46 M 27,60 h 46"/>';
const UNCLEAR_PATH =
	'<path stroke="#fff" stroke-width="7" fill="none" d="M 40,40 A 14.14 14.14 0 1 0 40,60 L 60,40 A 14.14 14.14 0 1 1 60,60 L 40,40"/>';
const WHITE_SLIGHTLY_BETTER_PATH =
	'<path fill="none" stroke="#fff" stroke-width="7" d="M50 51V5M27 28h46M27 64h46M27 78h46"/>';
const BLACK_SLIGHTLY_BETTER_PATH =
	'<path fill="none" stroke="#fff" stroke-width="7" d="M50 49v46M27 72h46M27 36h46M27 22h46"/>';
const WHITE_BETTER_PATH =
	'<path fill="none" stroke="#fff" stroke-width="7" d="M50 59V13M27 36h46M27 72h46"/>';
const BLACK_BETTER_PATH =
	'<path fill="none" stroke="#fff" stroke-width="7" d="M50 41v46M27 64h46M27 28h46"/>';
const WHITE_IS_WINNING_PATH =
	'<path fill="none" stroke="#fff" stroke-width="7" d="M29 27v46M6 50h46m8 0h36"/>';
const BLACK_IS_WINNING_PATH =
	'<path fill="none" stroke="#fff" stroke-width="8" d="M71 27v46m23-23H48m-8 0H4"/>';

const GLYPH_PATHS: Record<number, string> = {
	// 1: good move
	1: GOOD_PATH,
	// 2: mistake
	2: MISTAKE_PATH,
	// 3: brilliant move
	3: BRILLIANT_PATH,
	// 4: blunder
	4: BLUNDER_PATH,
	// 5: interesting move
	5: INTERESTING_PATH,
	// 6: dubious move (inaccuracy)
	6: INACCURACY_PATH,
	// 7: forced move (only move)
	7: ONLY_MOVE_PATH,
	// 10: drawish position (equal)
	10: EQUAL_PATH,
	// 13: unclear position
	13: UNCLEAR_PATH,
	// 14: white slightly better
	14: WHITE_SLIGHTLY_BETTER_PATH,
	// 15: black slightly better
	15: BLACK_SLIGHTLY_BETTER_PATH,
	// 16: white is better
	16: WHITE_BETTER_PATH,
	// 17: black is better
	17: BLACK_BETTER_PATH,
	// 18: white is winning
	18: WHITE_IS_WINNING_PATH,
	// 19: black is winning
	19: BLACK_IS_WINNING_PATH,
};

function glyphFill(nag: number): string {
	const fallback = QUALITY_FALLBACK_FILLS[nag];
	if (fallback !== undefined) {
		return `var(--color-nag-${nagQuality(nag)}, ${fallback})`;
	}
	return DEFAULT_FILLS[nag];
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
			customSvg: composeGlyph(glyphFill(nag), path)(shapes.length),
		});
	}
	// Right-most (first) badge paints last so it sits atop the overlapping
	// stack, matching lila's render-order fix.
	return shapes.reverse();
}
