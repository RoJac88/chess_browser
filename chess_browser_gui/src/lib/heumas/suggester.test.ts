import type { Dests, HeumasQuery, Square } from "solid-chessboard/core";
import { describe, expect, it } from "vitest";
import { createLegalMovesSuggester } from "./index";
import { createMaterialHeuristic } from "./material";
import type { HeumasMove, HeumasRankContext } from "./types";

function destsFrom(entries: [Square, Square[]][]): Dests {
	return new Map(entries);
}

function pieceQuery(square: Square): HeumasQuery {
	return { kind: "piece", square };
}

function squareQuery(square: Square): HeumasQuery {
	return { kind: "square", square };
}

const START = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

describe("createLegalMovesSuggester adapter", () => {
	it("returns no suggestions when dests are missing", () => {
		const suggest = createLegalMovesSuggester(() => undefined);
		expect(
			suggest(pieceQuery("e2"), { fen: START, turnColor: "white" }),
		).toEqual([]);
		expect(
			suggest(squareQuery("e4"), { fen: START, turnColor: "white" }),
		).toEqual([]);
	});

	it("defaults to the capture-first heuristic", () => {
		const suggest = createLegalMovesSuggester(() =>
			destsFrom([["d4", ["b3", "c6", "e6", "f5"]]]),
		);
		expect(
			suggest(pieceQuery("d4"), {
				fen: "8/8/2p5/5r2/3N4/8/8/8 w - - 0 1",
				turnColor: "white",
			}),
		).toEqual([
			{ orig: "d4", dest: "c6" },
			{ orig: "d4", dest: "f5" },
			{ orig: "d4", dest: "b3" },
			{ orig: "d4", dest: "e6" },
		]);
	});

	it("honors an explicit heuristic parameter", () => {
		const suggest = createLegalMovesSuggester(
			() => destsFrom([["d1", ["d2", "e2"]]]),
			createMaterialHeuristic(),
		);
		expect(
			suggest(pieceQuery("d1"), {
				fen: "8/8/8/8/8/8/3pr3/3Q4 w - - 0 1",
				turnColor: "white",
			}),
		).toEqual([
			{ orig: "d1", dest: "e2" },
			{ orig: "d1", dest: "d2" },
		]);
	});

	it("passes query, fen, turnColor, dests and a parsed board to the heuristic", () => {
		const seen: HeumasRankContext[] = [];
		const probe = {
			id: "probe",
			score(context: HeumasRankContext, move: HeumasMove) {
				seen.push(context);
				return move.orig === "e2" ? 1 : 0;
			},
		};
		const allDests = destsFrom([["e2", ["e4"]]]);
		const suggest = createLegalMovesSuggester(() => allDests, probe);
		expect(
			suggest(pieceQuery("e2"), { fen: START, turnColor: "white" }),
		).toEqual([{ orig: "e2", dest: "e4" }]);
		expect(seen).toHaveLength(1);
		const context = seen[0];
		expect(context.query).toEqual(pieceQuery("e2"));
		expect(context.fen).toBe(START);
		expect(context.turnColor).toBe("white");
		expect(context.dests).toBe(allDests);
		expect(context.board.e2).toEqual({ role: "pawn", color: "white" });
		expect(context.board.e4).toBeUndefined();
	});
});
