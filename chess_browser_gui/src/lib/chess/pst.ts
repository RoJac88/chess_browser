import type { Color, Role, Square } from "solid-chessboard/core";
import { fileOf, rankOf } from "solid-chessboard/core";

/**
 * Static piece-square tables (Michniewski's "Simplified Evaluation Function",
 * public domain), written from white's perspective with rank 8 first. The
 * king uses the midgame table; a g1 knight sits at -40 while an f3 knight
 * scores 0, and an f2 pawn (10) drops to -10 on f3 — so developing the
 * knight outranks the pawn push out of the box.
 */
const PAWN = [
	0, 0, 0, 0, 0, 0, 0, 0, 50, 50, 50, 50, 50, 50, 50, 50, 10, 10, 20, 30, 30,
	20, 10, 10, 5, 5, 10, 25, 25, 10, 5, 5, 0, 0, 0, 20, 20, 0, 0, 0, 5, -5, -10,
	0, 0, -10, -5, 5, 5, 10, 10, -20, -20, 10, 10, 5, 0, 0, 0, 0, 0, 0, 0, 0,
];

const KNIGHT = [
	-50, -40, -30, -30, -30, -30, -40, -50, -40, -20, 0, 0, 0, 0, -20, -40, -30,
	0, 10, 15, 15, 10, 0, -30, -30, 5, 15, 20, 20, 15, 5, -30, -30, 0, 15, 20, 20,
	15, 0, -30, -30, 5, 10, 15, 15, 10, 5, -30, -40, -20, 0, 5, 5, 0, -20, -40,
	-50, -40, -30, -30, -30, -30, -40, -50,
];

const BISHOP = [
	-20, -10, -10, -10, -10, -10, -10, -20, -10, 0, 0, 0, 0, 0, 0, -10, -10, 0, 5,
	10, 10, 5, 0, -10, -10, 5, 5, 10, 10, 5, 5, -10, -10, 0, 10, 10, 10, 10, 0,
	-10, -10, 10, 10, 10, 10, 10, 10, -10, -10, 5, 0, 0, 0, 0, 5, -10, -20, -10,
	-10, -10, -10, -10, -10, -20,
];

const ROOK = [
	0, 0, 0, 0, 0, 0, 0, 0, 5, 10, 10, 10, 10, 10, 10, 5, -5, 0, 0, 0, 0, 0, 0,
	-5, -5, 0, 0, 0, 0, 0, 0, -5, -5, 0, 0, 0, 0, 0, 0, -5, -5, 0, 0, 0, 0, 0, 0,
	-5, -5, 0, 0, 0, 0, 0, 0, -5, 0, 0, 0, 5, 5, 0, 0, 0,
];

const QUEEN = [
	-20, -10, -10, -5, -5, -10, -10, -20, -10, 0, 0, 0, 0, 0, 0, -10, -10, 0, 5,
	5, 5, 5, 0, -10, -5, 0, 5, 5, 5, 5, 0, -5, 0, 0, 5, 5, 5, 5, 0, -5, -10, 5, 5,
	5, 5, 5, 0, -10, -10, 0, 5, 0, 0, 0, 0, -10, -20, -10, -10, -5, -5, -10, -10,
	-20,
];

const KING_MIDGAME = [
	-30, -40, -40, -50, -50, -40, -40, -30, -30, -40, -40, -50, -50, -40, -40,
	-30, -30, -40, -40, -50, -50, -40, -40, -30, -30, -40, -40, -50, -50, -40,
	-40, -30, -20, -30, -30, -40, -40, -30, -30, -20, -10, -20, -20, -20, -20,
	-20, -20, -10, 20, 20, 0, 0, 0, 0, 20, 20, 20, 30, 10, 0, 0, 10, 30, 20,
];

const TABLES: Record<Role, readonly number[]> = {
	pawn: PAWN,
	knight: KNIGHT,
	bishop: BISHOP,
	rook: ROOK,
	queen: QUEEN,
	king: KING_MIDGAME,
};

export function pstValue(role: Role, square: Square, color: Color): number {
	const row = color === "white" ? 7 - rankOf(square) : rankOf(square);
	return TABLES[role][row * 8 + fileOf(square)];
}

export function pstDelta(
	role: Role,
	orig: Square,
	dest: Square,
	color: Color,
): number {
	return pstValue(role, dest, color) - pstValue(role, orig, color);
}
