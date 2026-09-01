import type { Dests, Square } from "solid-chessboard/core";
import { describe, expect, it } from "vitest";
import { createLegalMovesSuggester } from "./index";

function destsFrom(entries: [Square, Square[]][]): Dests {
	return new Map(entries);
}

function suggester(entries: [Square, Square[]][]) {
	return createLegalMovesSuggester(() => destsFrom(entries));
}

const START = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

describe("capture-first heuristic", () => {
	it("ranks quiet moves in board order", () => {
		const suggest = suggester([["e2", ["e4", "e3"]]]);
		expect(
			suggest(
				{ kind: "piece", square: "e2" },
				{ fen: START, turnColor: "white" },
			),
		).toEqual([
			{ orig: "e2", dest: "e3" },
			{ orig: "e2", dest: "e4" },
		]);
	});

	it("ranks captures before quiet moves, each in board order", () => {
		const suggest = suggester([["d4", ["b3", "c6", "e6", "f5"]]]);
		expect(
			suggest(
				{ kind: "piece", square: "d4" },
				{ fen: "8/8/2p5/5r2/3N4/8/8/8 w - - 0 1", turnColor: "white" },
			),
		).toEqual([
			{ orig: "d4", dest: "c6" },
			{ orig: "d4", dest: "f5" },
			{ orig: "d4", dest: "b3" },
			{ orig: "d4", dest: "e6" },
		]);
	});

	it("treats a pawn's diagonal move onto an empty square as a capture", () => {
		const suggest = suggester([["f5", ["e6", "f6", "g6"]]]);
		expect(
			suggest(
				{ kind: "piece", square: "f5" },
				{ fen: "8/8/8/4pP2/8/8/8/8 w - e6 0 1", turnColor: "white" },
			),
		).toEqual([
			{ orig: "f5", dest: "e6" },
			{ orig: "f5", dest: "g6" },
			{ orig: "f5", dest: "f6" },
		]);
	});

	it("answers square queries with every reaching origin in board order", () => {
		const suggest = suggester([
			["d1", ["d5"]],
			["c4", ["d5"]],
			["e4", ["d5"]],
		]);
		expect(
			suggest(
				{ kind: "square", square: "d5" },
				{ fen: "8/8/8/8/2P1P3/8/8/3Q4 w - - 0 1", turnColor: "white" },
			),
		).toEqual([
			{ orig: "c4", dest: "d5" },
			{ orig: "d1", dest: "d5" },
			{ orig: "e4", dest: "d5" },
		]);
	});
});
