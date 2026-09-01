import {
	type Dests,
	type HeumasSuggester,
	readFen,
} from "solid-chessboard/core";
import { createCaptureFirst } from "./captureFirst";
import type { HeumasHeuristic, HeumasRankContext } from "./types";

export { createCaptureFirst } from "./captureFirst";
export { createMaterialHeuristic } from "./material";
export type { Board, HeumasHeuristic, HeumasRankContext } from "./types";

/**
 * Heumas suggester backed by the host's legal-destination map (engine-computed
 * by chess_browser_core and carried on the game tree nodes). Delegates ranking
 * to the given heuristic (capture-first by default); an empty dests map
 * degrades every gesture to the contract's no-op.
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
		return heuristic.rank(rankContext);
	};
}
