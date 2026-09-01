import { SQUARES, type Square } from "solid-chessboard/core";
import type { HeumasHeuristic } from "./types";
import { byBoardOrder, isCapture } from "./util";

/**
 * Baseline heuristic: captures first, then quiet moves, both in stable board
 * order (en passant counts as a capture). `square` queries return every mover
 * reaching the pressed square in board order. Mirrors the ranking the app
 * shipped before heuristics became pluggable.
 */
export function createCaptureFirst(): HeumasHeuristic {
	return {
		id: "capture-first",
		rank(context) {
			const { query, dests, board } = context;
			if (query.kind === "piece") {
				const orig = query.square;
				const captures: Square[] = [];
				const quiet: Square[] = [];
				for (const dest of dests.get(orig) ?? []) {
					(isCapture(board, orig, dest) ? captures : quiet).push(dest);
				}
				captures.sort(byBoardOrder);
				quiet.sort(byBoardOrder);
				return [...captures, ...quiet].map((dest) => ({ orig, dest }));
			}
			const origs: Square[] = [];
			for (const sq of SQUARES) {
				if (dests.get(sq)?.includes(query.square)) origs.push(sq);
			}
			return origs.map((orig) => ({ orig, dest: query.square }));
		},
	};
}
