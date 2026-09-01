import { SQUARES, type Square } from "solid-chessboard/core";
import type { Board, HeumasHeuristic } from "./types";
import { byBoardOrder, isCapture, pieceValue } from "./util";

/** Material gained by capturing on `dest` (0 for quiet moves). */
function victimValue(board: Board, orig: Square, dest: Square): number {
	const target = board[dest];
	if (target !== undefined) return pieceValue(target.role);
	return isCapture(board, orig, dest) ? pieceValue("pawn") : 0;
}

function isPromotion(board: Board, orig: Square, dest: Square): boolean {
	const mover = board[orig];
	return (
		mover?.role === "pawn" && dest[1] === (mover.color === "white" ? "8" : "1")
	);
}

/**
 * Most-Victim/Least-Attacker ranking with promotions first:
 * promotions, then captures by victim value (descending), then quiet moves,
 * ties broken in board order. `square` queries rank origin squares by
 * attacker value ascending (recapture with a pawn before a queen), ties in
 * board order.
 */
export function createMaterialHeuristic(): HeumasHeuristic {
	return {
		id: "material",
		rank(context) {
			const { query, dests, board } = context;
			if (query.kind === "piece") {
				const orig = query.square;
				const targets = (dests.get(orig) ?? []).slice();
				targets.sort(compareDests(board, orig));
				return targets.map((dest) => ({ orig, dest }));
			}
			const origs: Square[] = [];
			for (const sq of SQUARES) {
				if (dests.get(sq)?.includes(query.square)) origs.push(sq);
			}
			origs.sort(byAttackerValue(board));
			return origs.map((orig) => ({ orig, dest: query.square }));
		},
	};
}

function compareDests(
	board: Board,
	orig: Square,
): (a: Square, b: Square) => number {
	return (a, b) => {
		const promo =
			Number(isPromotion(board, orig, b)) - Number(isPromotion(board, orig, a));
		if (promo !== 0) return promo;
		const victim = victimValue(board, orig, b) - victimValue(board, orig, a);
		if (victim !== 0) return victim;
		return byBoardOrder(a, b);
	};
}

function byAttackerValue(board: Board): (a: Square, b: Square) => number {
	return (a, b) => {
		const valueA = pieceValue(board[a]?.role ?? "king");
		const valueB = pieceValue(board[b]?.role ?? "king");
		if (valueA !== valueB) return valueA - valueB;
		return byBoardOrder(a, b);
	};
}
