import { describe, expect, it } from "vitest";
import { sourceEntryType } from "./path";

describe("sourceEntryType", () => {
	it("maps ChessBase sources by extension", () => {
		expect(sourceEntryType("/data/Mega.cbh")).toBe("chessbase");
		expect(sourceEntryType("/data/Mega.2cbh")).toBe("chessbase");
		expect(sourceEntryType("/data/Mega.2CBH")).toBe("chessbase");
	});

	it("maps cbdb databases by extension", () => {
		expect(sourceEntryType("/data/openings.cbdb")).toBe("database");
		expect(sourceEntryType("/data/openings.CBDB")).toBe("database");
	});

	it("defaults to pgn", () => {
		expect(sourceEntryType("/data/twic.pgn")).toBe("pgn_file");
		expect(sourceEntryType("/data/TWIC.PGN")).toBe("pgn_file");
		expect(sourceEntryType("/data/no-extension")).toBe("pgn_file");
		expect(sourceEntryType("")).toBe("pgn_file");
	});
});
