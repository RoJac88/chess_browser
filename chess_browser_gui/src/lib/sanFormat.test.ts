import { describe, expect, it } from "vitest";
import { formatSanLine } from "./sanFormat";

const START = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
const AFTER_E4 = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1";

describe("formatSanLine", () => {
	it("numbers a line from the starting position", () => {
		expect(formatSanLine(["e4", "e5", "Nf3"], START, "standard")).toBe(
			"1.e4 e5 2.Nf3",
		);
	});

	it("marks a line that starts with Black's move", () => {
		expect(formatSanLine(["e5", "Nf3", "Nc6"], AFTER_E4, "standard")).toBe(
			"1...e5 2.Nf3 Nc6",
		);
	});

	it("numbers from the position's own move, not from move 1", () => {
		const white = "6k1/p4R2/1p2p1p1/1P4P1/P3rn2/5N2/5P1K/8 w - - 0 52";
		expect(formatSanLine(["Rxa7", "Nd5", "Kg3"], white, "standard")).toBe(
			"52.Rxa7 Nd5 53.Kg3",
		);
		const black = "8/8/8/8/8/8/8/K1k5 b - - 3 40";
		expect(formatSanLine(["Kc2", "Ka2"], black, "standard")).toBe(
			"40...Kc2 41.Ka2",
		);
	});

	it("treats a FEN without move fields as White on move 1", () => {
		expect(formatSanLine(["e4", "e5"], "8/8/8/8/8/8/8/K1k5", "standard")).toBe(
			"1.e4 e5",
		);
	});

	it("renders figurines when asked", () => {
		expect(formatSanLine(["Nf3"], START, "figurine")).toBe("1.\u265Ef3");
	});

	it("returns an empty string for an empty line", () => {
		expect(formatSanLine([], AFTER_E4, "standard")).toBe("");
	});
});
