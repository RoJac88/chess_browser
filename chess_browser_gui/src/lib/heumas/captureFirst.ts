import type { HeumasHeuristic, HeumasMove } from "./types";
import { isCapture } from "./util";

/**
 * Baseline heuristic: captures before quiet moves, en passant included.
 * Board order (applied by the adapter's tie-break) does the rest. Mirrors
 * the ranking the app shipped before heuristics became pluggable — square
 * queries keep pure board order, without capture grouping.
 */
export function createCaptureFirst(): HeumasHeuristic {
	return {
		id: "capture-first",
		score(context, move: HeumasMove) {
			if (context.query.kind === "square") return 0;
			return isCapture(context.board, move.orig, move.dest) ? 1 : 0;
		},
	};
}
