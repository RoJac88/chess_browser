import type {
	Color,
	Dests,
	HeumasQuery,
	HeumasSuggestion,
	readFen,
	Square,
} from "solid-chessboard/core";

/** Parsed piece placement, as returned by `readFen`. */
export type Board = ReturnType<typeof readFen>;

/** A candidate move: the two squares a Heumas gesture can be about. */
export interface HeumasMove {
	orig: Square;
	dest: Square;
}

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
 * A ranking strategy for Heumas suggestions. The adapter filters the legal
 * moves down to the ones relevant for the gesture and asks the heuristic to
 * score each candidate; higher scores play first, ties keep board order.
 * Heuristics are pure functions — no DOM, no reactivity — so they can be
 * unit-tested and swapped freely. Internal complexity is unconstrained: a
 * heuristic may parse more, cache, or consult precomputed engine data.
 */
export interface HeumasHeuristic {
	readonly id: string;
	score(context: HeumasRankContext, move: HeumasMove): number;
}

export type { HeumasSuggestion };
