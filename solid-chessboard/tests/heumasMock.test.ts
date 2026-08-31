import { describe, expect, it } from "vitest";
import { createMockSuggester } from "../src/heumasMock";
import type { Dests, HeumasQuery } from "../src/types";

// White rook d1, white king e1, black pawn d4.
const FEN = "8/8/8/8/3p4/8/8/3R1K2";

describe("heumasMock", () => {
	it("ranks captures first for piece queries, then quiet moves in board order", () => {
		const dests: Dests = new Map([["d1", ["d2", "d4", "a1", "d8", "g1"]]]);
		const suggest = createMockSuggester(() => dests);
		const query: HeumasQuery = { kind: "piece", square: "d1" };
		expect(suggest(query, { fen: FEN, turnColor: "white" })).toEqual([
			{ orig: "d1", dest: "d4" }, // capture
			{ orig: "d1", dest: "a1" },
			{ orig: "d1", dest: "d2" },
			{ orig: "d1", dest: "d8" },
			{ orig: "d1", dest: "g1" },
		]);
	});

	it("ranks multiple captures among themselves in board order", () => {
		const dests: Dests = new Map([["d1", ["d4", "h1", "f1"]]]);
		// FEN with black pawns on d4 and h4? Use two black pawns: d4 + h5.
		const fen = "8/8/8/7p/3p4/8/8/3R1K2";
		const suggest = createMockSuggester(() => dests);
		expect(
			suggest({ kind: "piece", square: "d1" }, { fen, turnColor: "white" }),
		).toEqual([
			{ orig: "d1", dest: "d4" }, // h5 not reachable; both d4 and h1 targets: d4 capture, h1 quiet
			{ orig: "d1", dest: "f1" },
			{ orig: "d1", dest: "h1" },
		]);
	});

	it("returns square-query origins in board order", () => {
		const dests: Dests = new Map([
			["d1", ["d4"]],
			["b3", ["d4"]],
			["h1", ["d4"]],
		]);
		const suggest = createMockSuggester(() => dests);
		expect(
			suggest(
				{ kind: "square", square: "d4" },
				{ fen: FEN, turnColor: "white" },
			),
		).toEqual([
			{ orig: "b3", dest: "d4" },
			{ orig: "d1", dest: "d4" },
			{ orig: "h1", dest: "d4" },
		]);
	});

	it("captures rank by the moving side: quiet for black to move", () => {
		const dests: Dests = new Map([["d5", ["d4", "d1"]]]);
		const suggest = createMockSuggester(() => dests);
		// Black pawn d5: d4 is empty (quiet), d1 is the white rook (capture).
		const fen = "8/8/8/3p4/8/8/8/3R1K2";
		expect(
			suggest({ kind: "piece", square: "d5" }, { fen, turnColor: "black" }),
		).toEqual([
			{ orig: "d5", dest: "d1" },
			{ orig: "d5", dest: "d4" },
		]);
	});

	it("returns empty suggestions without dests or for unknown squares", () => {
		const suggest = createMockSuggester(() => undefined);
		expect(
			suggest(
				{ kind: "piece", square: "d1" },
				{ fen: FEN, turnColor: "white" },
			),
		).toEqual([]);
		const empty: Dests = new Map();
		const withEmpty = createMockSuggester(() => empty);
		expect(
			withEmpty(
				{ kind: "square", square: "d4" },
				{ fen: FEN, turnColor: "white" },
			),
		).toEqual([]);
	});

	it("is deterministic across repeated calls", () => {
		const dests: Dests = new Map([["d1", ["d4", "d2"]]]);
		const suggest = createMockSuggester(() => dests);
		const first = suggest(
			{ kind: "piece", square: "d1" },
			{ fen: FEN, turnColor: "white" },
		);
		const second = suggest(
			{ kind: "piece", square: "d1" },
			{ fen: FEN, turnColor: "white" },
		);
		expect(second).toEqual(first);
	});
});
