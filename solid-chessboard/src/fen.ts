import { square } from "./squares";
import type { FEN, Piece, Role, Square } from "./types";

const ROLES: Record<string, Role> = {
	p: "pawn",
	n: "knight",
	b: "bishop",
	r: "rook",
	q: "queen",
	k: "king",
};

const LETTERS: Record<Role, string> = {
	pawn: "p",
	knight: "n",
	bishop: "b",
	rook: "r",
	queen: "q",
	king: "k",
};

/** Chessground parity: the `start` shorthand resolves to the initial placement. */
const INITIAL_PLACEMENT = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR";

/**
 * Parses the piece-placement field of a FEN into a square → piece map.
 *
 * Lenient like chessground's `fen.read`: accepts partial FENs (fewer than 8
 * ranks, missing turn/castling/etc. fields), fills ranks from rank 8
 * downwards, and ignores unknown characters. Performs no chess-rule
 * validation — the board renders whatever it is given.
 */
export function read(fen: FEN): Record<Square, Piece> {
	if (fen === "start") fen = INITIAL_PLACEMENT;
	const pieces: Record<Square, Piece> = {};
	let rank = 7;
	let file = 0;
	for (const c of fen) {
		if (c === " " || c === "[") break; // end of the piece-placement field
		if (c === "/") {
			rank--;
			file = 0;
			continue;
		}
		const code = c.codePointAt(0);
		if (code === undefined) continue;
		if (code > 48 && code < 57) {
			// digit 1–8: skip that many files
			file += code - 48;
			continue;
		}
		const role = ROLES[c.toLowerCase()];
		// Lenient: skip anything that is not a piece or lies outside the board.
		if (!role || file > 7 || rank < 0) continue;
		pieces[square(file, rank)] = {
			role,
			color: c === c.toLowerCase() ? "black" : "white",
		};
		file++;
	}
	return pieces;
}

/**
 * Serializes a square → piece map into the piece-placement field of a FEN
 * (ranks 8 → 1, digit runs collapsed). Mirrors chessground's `fen.write`:
 * turn, castling, en-passant and counters are host-owned and not emitted.
 */
export function write(pieces: Record<Square, Piece>): FEN {
	const ranks: string[] = [];
	for (let rank = 7; rank >= 0; rank--) {
		let row = "";
		let empty = 0;
		for (let file = 0; file < 8; file++) {
			const piece = pieces[square(file, rank)];
			if (piece === undefined) {
				empty++;
				continue;
			}
			if (empty > 0) {
				row += String(empty);
				empty = 0;
			}
			const letter = LETTERS[piece.role];
			row += piece.color === "white" ? letter.toUpperCase() : letter;
		}
		if (empty > 0) row += String(empty);
		ranks.push(row);
	}
	return ranks.join("/");
}
