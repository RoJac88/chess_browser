import type { Dests, Square } from "solid-chessboard/core";
import { describe, expect, it } from "vitest";
import { createLegalMovesSuggester, createMaterialHeuristic } from "./index";

function destsFrom(entries: [Square, Square[]][]): Dests {
	return new Map(entries);
}

function suggester(entries: [Square, Square[]][]) {
	return createLegalMovesSuggester(
		() => destsFrom(entries),
		createMaterialHeuristic(),
	);
}

const START = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

describe("material heuristic", () => {
	it("ranks captures by victim value descending", () => {
		const suggest = suggester([["d1", ["d2", "e2"]]]);
		expect(
			suggest(
				{ kind: "piece", square: "d1" },
				{ fen: "8/8/8/8/8/8/3pr3/3Q4 w - - 0 1", turnColor: "white" },
			),
		).toEqual([
			{ orig: "d1", dest: "e2" },
			{ orig: "d1", dest: "d2" },
		]);
	});

	it("ranks capture-promotions above quiet promotions by victim value", () => {
		const suggest = suggester([["b7", ["a8", "b8", "c8"]]]);
		expect(
			suggest(
				{ kind: "piece", square: "b7" },
				{ fen: "r1b5/1P6/8/8/8/8/8/8 w - - 0 1", turnColor: "white" },
			),
		).toEqual([
			{ orig: "b7", dest: "a8" },
			{ orig: "b7", dest: "c8" },
			{ orig: "b7", dest: "b8" },
		]);
	});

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

	it("answers square queries with the cheapest attacker first", () => {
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
			{ orig: "e4", dest: "d5" },
			{ orig: "d1", dest: "d5" },
		]);
	});
});
