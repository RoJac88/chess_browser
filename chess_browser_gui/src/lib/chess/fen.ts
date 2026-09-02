import {
	type Color,
	type Piece,
	readFen,
	type Square,
	writeFen,
} from "solid-chessboard/core";

export const INITIAL_FEN =
	"rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

export const EMPTY_FEN = "8/8/8/8/8/8/8/8 w - - 0 1";

export interface CastlingRights {
	whiteOO: boolean;
	whiteOOO: boolean;
	blackOO: boolean;
	blackOOO: boolean;
}

/** A structurally valid FEN, split into host-editable state. */
export interface FullFen {
	pieces: Record<Square, Piece>;
	turn: Color;
	castling: CastlingRights;
	ep: Square | null;
	halfmove: number;
	fullmove: number;
}

const PIECE_LETTERS = new Set([
	"p",
	"n",
	"b",
	"r",
	"q",
	"k",
	"P",
	"N",
	"B",
	"R",
	"Q",
	"K",
]);

/** Eight ranks, each with single digits and piece letters summing to 8 files. */
function isWellFormedPlacement(placement: string): boolean {
	const ranks = placement.split("/");
	if (ranks.length !== 8) return false;
	for (const rank of ranks) {
		if (rank.length === 0) return false;
		let files = 0;
		let prevDigit = false;
		for (const c of rank) {
			if (c >= "1" && c <= "8") {
				// Adjacent digits never occur in FEN ("44" instead of "8").
				if (prevDigit) return false;
				prevDigit = true;
				files += Number.parseInt(c, 10);
			} else {
				if (!PIECE_LETTERS.has(c)) return false;
				prevDigit = false;
				files += 1;
			}
		}
		if (files !== 8) return false;
	}
	return true;
}

/**
 * Strict structural validation of a six-field FEN. Deliberately performs no
 * chess-legality checks (king counts, checks, ...): the board editor hosts
 * arbitrary setups, and mask positions may be kingless.
 */
export function parseFen(fen: string): FullFen | null {
	const fields = fen.trim().split(/\s+/);
	if (fields.length !== 6) return null;
	const [placement, turn, castling, ep, halfmove, fullmove] = fields;

	if (!isWellFormedPlacement(placement)) return null;
	if (turn !== "w" && turn !== "b") return null;
	if (castling !== "-") {
		const chars = new Set(castling);
		if (chars.size !== castling.length) return null;
		for (const c of chars) {
			if (c !== "K" && c !== "Q" && c !== "k" && c !== "q") return null;
		}
	}
	let epSquare: Square | null = null;
	if (ep !== "-") {
		if (!/^[a-h][36]$/.test(ep)) return null;
		epSquare = ep;
	}
	if (!/^\d+$/.test(halfmove) || !/^\d+$/.test(fullmove)) return null;

	return {
		pieces: readFen(placement),
		turn: turn === "w" ? "white" : "black",
		castling: {
			whiteOO: castling.includes("K"),
			whiteOOO: castling.includes("Q"),
			blackOO: castling.includes("k"),
			blackOOO: castling.includes("q"),
		},
		ep: epSquare,
		halfmove: Number.parseInt(halfmove, 10),
		fullmove: Number.parseInt(fullmove, 10),
	};
}

/**
 * Cheap routing heuristic for clipboard paste: FEN-shaped input is sent to the
 * backend FEN validator, everything else to the PGN parser. Deliberately
 * lenient (4-6 fields, any castling chars) because the backend is the validity
 * arbiter; PGN movetext never matches (no "/" in tokens).
 */
export function looksLikeFen(fen: string): boolean {
	const fields = fen.trim().split(/\s+/);
	if (fields.length < 4 || fields.length > 6) return false;
	if (fields[0].split("/").length !== 8) return false;
	return fields[1] === "w" || fields[1] === "b";
}

/** Canonical serialization: castling in KQkq order, "-" for empty fields. */
export function formatFen(state: FullFen): string {
	const c = state.castling;
	const castling =
		(c.whiteOO ? "K" : "") +
		(c.whiteOOO ? "Q" : "") +
		(c.blackOO ? "k" : "") +
		(c.blackOOO ? "q" : "");
	return `${writeFen(state.pieces)} ${state.turn === "white" ? "w" : "b"} ${castling || "-"} ${state.ep ?? "-"} ${state.halfmove} ${state.fullmove}`;
}

/** Blank board, white to move, no rights — fallback for invalid input. */
export function emptyFenState(): FullFen {
	return {
		pieces: {},
		turn: "white",
		castling: {
			whiteOO: false,
			whiteOOO: false,
			blackOO: false,
			blackOOO: false,
		},
		ep: null,
		halfmove: 0,
		fullmove: 1,
	};
}
