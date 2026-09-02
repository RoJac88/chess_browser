import { describe, expect, it } from "vitest";
import {
	EMPTY_FEN,
	emptyFenState,
	formatFen,
	INITIAL_FEN,
	looksLikeFen,
	parseFen,
} from "./fen";

describe("parseFen", () => {
	it("parses the initial position", () => {
		const state = parseFen(INITIAL_FEN);
		expect(state).not.toBeNull();
		expect(state?.turn).toBe("white");
		expect(state?.castling).toEqual({
			whiteOO: true,
			whiteOOO: true,
			blackOO: true,
			blackOOO: true,
		});
		expect(state?.ep).toBeNull();
		expect(state?.halfmove).toBe(0);
		expect(state?.fullmove).toBe(1);
		expect(state?.pieces.e1).toEqual({ role: "king", color: "white" });
		expect(state?.pieces.e8).toEqual({ role: "king", color: "black" });
		expect(state?.pieces.e2).toEqual({ role: "pawn", color: "white" });
		expect(state?.pieces.e4).toBeUndefined();
		expect(Object.keys(state?.pieces ?? {}).length).toBe(32);
	});

	it("parses an en passant target and counters", () => {
		const state = parseFen(
			"rnbqkbnr/ppp1pppp/8/3p4/4P3/8/PPPP1PPP/RNBQKBNR w KQkq d6 0 2",
		);
		expect(state?.ep).toBe("d6");
		expect(state?.halfmove).toBe(0);
		expect(state?.fullmove).toBe(2);
		expect(state?.pieces.d5).toEqual({ role: "pawn", color: "black" });
	});

	it("accepts surrounding and repeated whitespace", () => {
		expect(parseFen(`  ${EMPTY_FEN.replace(/ /g, "  ")}  `)?.turn).toBe(
			"white",
		);
	});

	it("parses a partial castling subset in any order", () => {
		const state = parseFen("8/8/8/8/8/8/8/8 w qk - 0 1");
		expect(state?.castling).toEqual({
			whiteOO: false,
			whiteOOO: false,
			blackOO: true,
			blackOOO: true,
		});
	});

	it("rejects malformed field counts", () => {
		expect(parseFen("8/8/8/8/8/8/8/8 w - - 0")).toBeNull();
		expect(parseFen("8/8/8/8/8/8/8/8 w - - 0 1 extra")).toBeNull();
		expect(parseFen("")).toBeNull();
	});

	it("rejects malformed placements", () => {
		expect(parseFen("8/8/8/8/8/8/8 w - - 0 1")).toBeNull(); // 7 ranks
		expect(parseFen("8/8/8/8/8/8/8/8/8 w - - 0 1")).toBeNull(); // 9 ranks
		expect(parseFen("9/8/8/8/8/8/8/8 w - - 0 1")).toBeNull(); // digit 9
		expect(parseFen("44/8/8/8/8/8/8/8 w - - 0 1")).toBeNull(); // adjacent digits
		expect(parseFen("rnbqkbnrr/8/8/8/8/8/8/8 w - - 0 1")).toBeNull(); // 9 files
		expect(parseFen("rnbqkbnr/8/8/8/8/8/8/7 w - - 0 1")).toBeNull(); // 7 files
		expect(parseFen("xnbqkbnr/8/8/8/8/8/8/8 w - - 0 1")).toBeNull(); // bad letter
		expect(parseFen("8//8/8/8/8/8/8 w - - 0 1")).toBeNull(); // empty rank
	});

	it("rejects malformed non-placement fields", () => {
		expect(parseFen("8/8/8/8/8/8/8/8 x - - 0 1")).toBeNull();
		expect(parseFen("8/8/8/8/8/8/8/8 w KQkqK - 0 1")).toBeNull(); // duplicate
		expect(parseFen("8/8/8/8/8/8/8/8 w Kz - 0 1")).toBeNull(); // bad char
		expect(parseFen("8/8/8/8/8/8/8/8 w - e4 0 1")).toBeNull(); // ep rank 4
		expect(parseFen("8/8/8/8/8/8/8/8 w - i3 0 1")).toBeNull(); // bad file
		expect(parseFen("8/8/8/8/8/8/8/8 w - - x 1")).toBeNull();
		expect(parseFen("8/8/8/8/8/8/8/8 w - - 0 y")).toBeNull();
	});
});

describe("looksLikeFen", () => {
	it("accepts a standard six-field FEN", () => {
		expect(looksLikeFen(INITIAL_FEN)).toBe(true);
		expect(looksLikeFen(EMPTY_FEN)).toBe(true);
	});

	it("accepts lenient variants the backend may still validate", () => {
		expect(looksLikeFen("8/8/8/8/8/8/8/8 w - -")).toBe(true); // no counters
		expect(
			looksLikeFen("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w HAha -"),
		).toBe(true); // Shredder castling
		expect(looksLikeFen(`  ${INITIAL_FEN}  \n`)).toBe(true); // whitespace
	});

	it("rejects PGN text and junk", () => {
		expect(
			looksLikeFen('[Event "?"]\n[Result "*"]\n\n1. e4 e5 2. Nf3 Nc6 *'),
		).toBe(false);
		expect(looksLikeFen("1. e4 e5 2. Nf3 Nc6 *")).toBe(false);
		expect(looksLikeFen("e4 e5 Nf3")).toBe(false);
		expect(looksLikeFen("{a comment with slashes 1/2-1/2}")).toBe(false);
		expect(looksLikeFen("")).toBe(false);
		expect(looksLikeFen("   \n  ")).toBe(false);
		expect(
			looksLikeFen("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR x - - 0 1"),
		).toBe(false); // bad turn
		expect(
			looksLikeFen(
				"rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w - - 0 1 junk extra more",
			),
		).toBe(false); // too many fields
	});
});

describe("formatFen", () => {
	it("formats an empty state back to EMPTY_FEN", () => {
		expect(formatFen(emptyFenState())).toBe(EMPTY_FEN);
	});

	it("round-trips the initial position", () => {
		const state = parseFen(INITIAL_FEN);
		expect(state && formatFen(state)).toBe(INITIAL_FEN);
	});

	it("canonicalizes castling field order", () => {
		const state = parseFen("8/8/8/8/8/8/8/8 w qk - 3 42");
		expect(state && formatFen(state)).toBe("8/8/8/8/8/8/8/8 w kq - 3 42");
	});

	it("omits empty castling rights as a dash", () => {
		const state = parseFen("8/8/8/8/8/8/8/8 b KQkq - 0 1");
		if (state) {
			state.castling = {
				whiteOO: false,
				whiteOOO: false,
				blackOO: false,
				blackOOO: false,
			};
		}
		expect(state && formatFen(state)).toBe("8/8/8/8/8/8/8/8 b - - 0 1");
	});
});
