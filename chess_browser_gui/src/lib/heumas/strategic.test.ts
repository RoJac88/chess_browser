import { readFen, type Square } from "solid-chessboard/core";
import { describe, expect, it } from "vitest";
import { createLegalMovesSuggester, createStrategicHeuristic } from "./index";
import type { MoveIntel, ReplyLookup, ReplyMoves } from "./strategic";

function destsFrom(entries: [Square, Square[]][]) {
	return new Map(entries);
}

function suggester(entries: [Square, Square[]][], lookup?: ReplyLookup) {
	return createLegalMovesSuggester(
		() => destsFrom(entries),
		createStrategicHeuristic(lookup),
	);
}

const START = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
const QUEEN_TAKES_ROOK_FEN = "8/8/8/8/8/8/3r4/3Q1K2 w - - 0 1";
const SICILIAN_FEN =
	"r1bqkb1r/pppp1ppp/2n2n2/4p3/3NP3/2N5/PPP2PPP/R1BQKB1R w KQkq - 0 6";
const NB5_A6_FEN =
	"r1bqkb1r/1p1p1ppp/p1n2n2/1N2p1B1/4P3/2N5/PPP2PPP/R2QKB1R w KQkq - 0 8";

function intelFor(
	moves: Record<string, { gives_check?: boolean; threat_after?: number }>,
	threat = 0,
): ReplyMoves {
	const all: Record<string, MoveIntel> = {};
	for (const [uci, partial] of Object.entries(moves)) {
		all[uci] = {
			gives_check: partial.gives_check ?? false,
			threat_after: partial.threat_after ?? 0,
			replies: {},
		};
	}
	return { threat, moves: all };
}

const quietLookup: ReplyLookup = () => intelFor({});

describe("strategic heuristic", () => {
	it("prefers Nf3 to the f3 pawn push on a square tap (static terms only)", () => {
		const suggest = suggester([
			["g1", ["f3"]],
			["f2", ["f3"]],
		]);
		expect(
			suggest(
				{ kind: "square", square: "f3" },
				{ fen: START, turnColor: "white" },
			),
		).toEqual([
			{ orig: "g1", dest: "f3" },
			{ orig: "f2", dest: "f3" },
		]);
	});

	it("keeps the same ranking once engine intel is available", () => {
		const suggest = suggester(
			[
				["g1", ["f3"]],
				["f2", ["f3"]],
			],
			quietLookup,
		);
		expect(
			suggest(
				{ kind: "square", square: "f3" },
				{ fen: START, turnColor: "white" },
			),
		).toEqual([
			{ orig: "g1", dest: "f3" },
			{ orig: "f2", dest: "f3" },
		]);
	});

	it("scores a move identically regardless of which query produced it", () => {
		const lookup: ReplyLookup = () =>
			intelFor({ g1f3: { gives_check: true, threat_after: 5 } }, 3);
		const heuristic = createStrategicHeuristic(lookup);
		const board = readFen(START);
		const move = { orig: "g1", dest: "f3" };
		const pieceScore = heuristic.score(
			{
				query: { kind: "piece", square: "g1" },
				fen: START,
				turnColor: "white",
				dests: new Map(),
				board,
			},
			move,
		);
		const squareScore = heuristic.score(
			{
				query: { kind: "square", square: "f3" },
				fen: START,
				turnColor: "white",
				dests: new Map(),
				board,
			},
			move,
		);
		expect(pieceScore).toBe(squareScore);
	});

	it("ranks the g1 knight's moves by piece-square tables", () => {
		const suggest = suggester([["g1", ["e2", "f3", "h3"]]]);
		expect(
			suggest(
				{ kind: "piece", square: "g1" },
				{ fen: START, turnColor: "white" },
			),
		).toEqual([
			{ orig: "g1", dest: "f3" },
			{ orig: "g1", dest: "e2" },
			{ orig: "g1", dest: "h3" },
		]);
	});

	it("deprioritizes shield-weakening pawn pushes", () => {
		const suggest = suggester([["f2", ["f3", "f4"]]]);
		expect(
			suggest(
				{ kind: "piece", square: "f2" },
				{ fen: START, turnColor: "white" },
			),
		).toEqual([
			{ orig: "f2", dest: "f4" },
			{ orig: "f2", dest: "f3" },
		]);
	});

	it("ranks captures by victim value above quiet moves", () => {
		const suggest = suggester([["d1", ["d2", "e2"]]], quietLookup);
		expect(
			suggest(
				{ kind: "piece", square: "d1" },
				{ fen: QUEEN_TAKES_ROOK_FEN, turnColor: "white" },
			),
		).toEqual([
			{ orig: "d1", dest: "d2" },
			{ orig: "d1", dest: "e2" },
		]);
	});

	it("demotes a capture that hangs the mover (threat_after)", () => {
		const suggest = suggester([["d1", ["d2", "e2"]]], () =>
			intelFor({ d1d2: { threat_after: 400 } }),
		);
		expect(
			suggest(
				{ kind: "piece", square: "d1" },
				{ fen: QUEEN_TAKES_ROOK_FEN, turnColor: "white" },
			),
		).toEqual([
			{ orig: "d1", dest: "e2" },
			{ orig: "d1", dest: "d2" },
		]);
	});

	it("boosts moves that give check", () => {
		const suggest = suggester([["g1", ["e2", "f3", "h3"]]], () =>
			intelFor({ g1h3: { gives_check: true } }),
		);
		expect(
			suggest(
				{ kind: "piece", square: "g1" },
				{ fen: START, turnColor: "white" },
			),
		).toEqual([
			{ orig: "g1", dest: "h3" },
			{ orig: "g1", dest: "f3" },
			{ orig: "g1", dest: "e2" },
		]);
	});

	it("prefers the attacked knight's escape to a bishop developing move (b5 tap)", () => {
		const suggest = suggester(
			[
				["d4", ["b5"]],
				["f1", ["b5"]],
			],
			() =>
				intelFor(
					{ d4b5: { threat_after: 0 }, f1b5: { threat_after: 320 } },
					320,
				),
		);
		expect(
			suggest(
				{ kind: "square", square: "b5" },
				{ fen: SICILIAN_FEN, turnColor: "white" },
			),
		).toEqual([
			{ orig: "d4", dest: "b5" },
			{ orig: "f1", dest: "b5" },
		]);
	});

	it("moves the attacked knight when tapping the escape square (a3 tap)", () => {
		const suggest = suggester(
			[
				["b5", ["a3"]],
				["a2", ["a3"]],
			],
			() =>
				intelFor(
					{ b5a3: { threat_after: 0 }, a2a3: { threat_after: 220 } },
					220,
				),
		);
		expect(
			suggest(
				{ kind: "square", square: "a3" },
				{ fen: NB5_A6_FEN, turnColor: "white" },
			),
		).toEqual([
			{ orig: "b5", dest: "a3" },
			{ orig: "a2", dest: "a3" },
		]);
	});

	it("degrades to static terms on a cold cache, where Bb5 still wins the b5 tap", () => {
		const suggest = suggester([
			["d4", ["b5"]],
			["f1", ["b5"]],
		]);
		expect(
			suggest(
				{ kind: "square", square: "b5" },
				{ fen: SICILIAN_FEN, turnColor: "white" },
			),
		).toEqual([
			{ orig: "f1", dest: "b5" },
			{ orig: "d4", dest: "b5" },
		]);
	});

	it("ranks a full move set with engine intel well within the gesture budget", () => {
		const entries: [Square, Square[]][] = [
			["a2", ["a3", "a4"]],
			["b2", ["b3", "b4"]],
			["c2", ["c3", "c4"]],
			["d2", ["d3", "d4"]],
			["e2", ["e3", "e4"]],
			["f2", ["f3", "f4"]],
			["g2", ["g3", "g4"]],
			["h2", ["h3", "h4"]],
			["g1", ["e2", "f3", "h3"]],
			["b1", ["a3", "c3"]],
			["a1", ["b1"]],
			["h1", ["g1"]],
			["d1", ["e2"]],
			["c1", ["d2"]],
			["f1", ["e2"]],
		];
		const suggest = suggester(entries, quietLookup);
		const start = performance.now();
		const suggestions = suggest(
			{ kind: "square", square: "e2" },
			{ fen: START, turnColor: "white" },
		);
		expect(performance.now() - start).toBeLessThan(250);
		expect(suggestions[0]).toEqual({ orig: "g1", dest: "e2" });
	});
});
