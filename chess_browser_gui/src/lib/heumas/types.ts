import type {
	Color,
	Dests,
	HeumasQuery,
	HeumasSuggestion,
	readFen,
} from "solid-chessboard/core";

/** Parsed piece placement, as returned by `readFen`. */
export type Board = ReturnType<typeof readFen>;

/**
 * Everything a heuristic may consult to rank one gesture: the board query,
 * the position it was issued in, and the host's legal-destination map.
 * `board` is parsed once per suggestion fetch and shared across heuristics.
 */
export interface HeumasRankContext {
	query: HeumasQuery;
	fen: string;
	turnColor: Color;
	dests: Dests;
	board: Board;
}

/**
 * A ranking strategy for Heumas suggestions. Heuristics are pure functions
 * of the rank context — no DOM, no reactivity — so they can be unit-tested
 * and swapped freely. Internal complexity is unconstrained: a heuristic may
 * parse more, cache, or consult precomputed engine data.
 */
export interface HeumasHeuristic {
	readonly id: string;
	rank(context: HeumasRankContext): HeumasSuggestion[];
}
