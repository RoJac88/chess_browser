import { describe, expect, it } from "vitest";
import { read, write } from "../src/fen";

const START = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR";

describe("fen.read", () => {
	it("parses the standard start position", () => {
		const pieces = read(`${START} w KQkq - 0 1`);
		expect(Object.keys(pieces)).toHaveLength(32);
		expect(pieces.a1).toEqual({ role: "rook", color: "white" });
		expect(pieces.e8).toEqual({ role: "king", color: "black" });
		expect(pieces.f7).toEqual({ role: "pawn", color: "black" });
		expect(pieces.h2).toEqual({ role: "pawn", color: "white" });
	});

	it("accepts a FEN without trailing fields", () => {
		expect(Object.keys(read(START))).toHaveLength(32);
	});

	it("parses an empty board", () => {
		expect(read("8/8/8/8/8/8/8/8")).toEqual({});
	});

	it("handles digit runs and mixed ranks", () => {
		const pieces = read("4P3/8/8/8/8/8/8/4p3");
		expect(Object.keys(pieces)).toEqual(["e8", "e1"]);
		expect(pieces.e8).toEqual({ role: "pawn", color: "white" });
		expect(pieces.e1).toEqual({ role: "pawn", color: "black" });
	});

	it("fills partial boards from rank 8 downwards", () => {
		expect(read("K7")).toEqual({ a8: { role: "king", color: "white" } });
	});

	it("ignores unknown characters and out-of-board content", () => {
		expect(read("xz8/8/8/8/8/8/8/8")).toEqual({});
	});

	it("accepts chessground's 'start' shorthand", () => {
		const pieces = read("start");
		expect(Object.keys(pieces)).toHaveLength(32);
		expect(pieces.e2).toEqual({ role: "pawn", color: "white" });
		expect(pieces.e8).toEqual({ role: "king", color: "black" });
	});

	it("truncates at chessground's holdings delimiter and tolerates ~ markers", () => {
		// '~' promoted markers do not advance the file (chessground parity).
		expect(read("Q~7/8/8/8/8/8/8/8")).toEqual({
			a8: { role: "queen", color: "white" },
		});
		// '[' opens a holdings block: placement ends there (chessground parity).
		expect(read("8/8/8/8/8/8/8/8[pP]")).toEqual({});
	});
});

describe("fen.write", () => {
	it("round-trips the start position placement", () => {
		expect(write(read(`${START} w KQkq - 0 1`))).toBe(START);
	});

	it("writes an empty board", () => {
		expect(write(read("8/8/8/8/8/8/8/8"))).toBe("8/8/8/8/8/8/8/8");
	});

	it("collapses digit runs and orders ranks 8 → 1", () => {
		expect(write(read("4P3/8/8/8/8/8/8/4p3"))).toBe("4P3/8/8/8/8/8/8/4p3");
	});

	it("reflects optimistic moves (e2e4)", () => {
		expect(
			write(
				read("rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq e3 0 1"),
			),
		).toBe("rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR");
	});
});
