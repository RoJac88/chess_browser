import {
	type Dests,
	type HeumasQuery,
	type HeumasSuggester,
	readFen,
	SQUARES,
} from "solid-chessboard/core";
import { createCaptureFirst } from "./captureFirst";
import type { HeumasHeuristic, HeumasMove, HeumasRankContext } from "./types";
import { byBoardOrder } from "./util";

export { createCaptureFirst } from "./captureFirst";
export { createMaterialHeuristic } from "./material";
export type {
	MoveIntel,
	ReplyLookup,
	ReplyMoves,
} from "./strategic";
export { createStrategicHeuristic } from "./strategic";
export type {
	Board,
	HeumasHeuristic,
	HeumasMove,
	HeumasRankContext,
} from "./types";

/** All legal moves involving the queried piece, or reaching the queried square. */
function candidatesFor(query: HeumasQuery, dests: Dests): HeumasMove[] {
	if (query.kind === "piece") {
		const targets = (dests.get(query.square) ?? []).slice().sort(byBoardOrder);
		return targets.map((dest) => ({ orig: query.square, dest }));
	}
	const moves: HeumasMove[] = [];
	for (const sq of SQUARES) {
		if (dests.get(sq)?.includes(query.square)) {
			moves.push({ orig: sq, dest: query.square });
		}
	}
	return moves;
}

/**
 * Heumas suggester backed by the host's legal-destination map (engine-computed
 * by chess_browser_core and carried on the game tree nodes). The pipeline:
 * gather all legal moves, filter them to the clicked piece or square, score
 * each candidate with the heuristic (capture-first by default) and play the
 * best one; ties keep board order. An empty dests map degrades every gesture
 * to the contract's no-op.
 */
export function createLegalMovesSuggester(
	dests: () => Dests | undefined,
	heuristic: HeumasHeuristic = createCaptureFirst(),
): HeumasSuggester {
	return (query, context) => {
		const allDests = dests();
		if (!allDests) return [];
		const rankContext: HeumasRankContext = {
			query,
			fen: context.fen,
			turnColor: context.turnColor,
			dests: allDests,
			board: readFen(context.fen),
		};
		const scored = candidatesFor(query, allDests).map((move) => ({
			move,
			score: heuristic.score(rankContext, move),
		}));
		scored.sort((a, b) => b.score - a.score);
		return scored.map((entry) => entry.move);
	};
}
