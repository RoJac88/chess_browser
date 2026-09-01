import type { Board, HeumasHeuristic, HeumasMove } from "./types";
import { isCapture, pieceValue } from "./util";

/** Material gained by capturing on `dest` (0 for quiet moves). */
function victimValue(board: Board, move: HeumasMove): number {
	const target = board[move.dest];
	if (target !== undefined) return pieceValue(target.role);
	return isCapture(board, move.orig, move.dest) ? pieceValue("pawn") : 0;
}

function isPromotion(board: Board, move: HeumasMove): boolean {
	const mover = board[move.orig];
	return (
		mover?.role === "pawn" &&
		move.dest[1] === (mover.color === "white" ? "8" : "1")
	);
}

/**
 * Most-Victim/Least-Attacker ranking: promotions first, then captures by
 * victim value (with the cheapest attacker preferred), quiet moves last.
 * On `square` queries quiet origins still prefer the cheapest attacker
 * (recapture with a pawn before a queen). The adapter's board-order
 * tie-break resolves the remaining ties.
 */
export function createMaterialHeuristic(): HeumasHeuristic {
	return {
		id: "material",
		score(context, move: HeumasMove) {
			const { board, query } = context;
			const victim = victimValue(board, move);
			const attacker = pieceValue(board[move.orig]?.role ?? "king");
			if (isPromotion(board, move)) return 1000 + victim * 10;
			if (victim > 0) return victim * 10 - attacker;
			return query.kind === "square" ? -attacker : 0;
		},
	};
}
