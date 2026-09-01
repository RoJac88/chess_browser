import { describe, expect, it } from "vitest";
import { pstDelta, pstValue } from "./pst";

describe("piece-square tables", () => {
	it("scores a g1 knight low and an f3 knight high", () => {
		expect(pstValue("knight", "g1", "white")).toBe(-40);
		expect(pstValue("knight", "f3", "white")).toBe(10);
	});

	it("scores an f2 pawn above an f3 pawn", () => {
		expect(pstValue("pawn", "f2", "white")).toBe(10);
		expect(pstValue("pawn", "f3", "white")).toBe(-10);
	});

	it("mirrors the tables for black", () => {
		expect(pstValue("knight", "g8", "black")).toBe(-40);
		expect(pstValue("pawn", "e7", "black")).toBe(-20);
	});

	it("computes the development delta for Nf3", () => {
		expect(pstDelta("knight", "g1", "f3", "white")).toBe(50);
		expect(pstDelta("pawn", "f2", "f3", "white")).toBe(-20);
	});
});
