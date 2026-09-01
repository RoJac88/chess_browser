import {
	type Piece,
	type Role,
	SQUARES,
	type Square,
} from "solid-chessboard/core";
import type { Board } from "./types";

const BOARD_ORDER: ReadonlyMap<Square, number> = new Map(
	SQUARES.map((sq, index): [Square, number] => [sq, index]),
);

/** Stable a1 → h8 ordering (SQUARES index). */
export function byBoardOrder(a: Square, b: Square): number {
	return (BOARD_ORDER.get(a) ?? 0) - (BOARD_ORDER.get(b) ?? 0);
}

/**
 * Whether moving `orig` → `dest` captures anything. A legal destination on an
 * occupied square is always an enemy piece; an empty destination is a capture
 * only for a pawn moving diagonally (en passant).
 */
export function isCapture(board: Board, orig: Square, dest: Square): boolean {
	const mover: Piece | undefined = board[orig];
	const target: Piece | undefined = board[dest];
	if (target !== undefined) {
		return mover === undefined || target.color !== mover.color;
	}
	return mover?.role === "pawn" && dest[0] !== orig[0];
}

const PIECE_VALUES: Record<Role, number> = {
	pawn: 1,
	knight: 3,
	bishop: 3,
	rook: 5,
	queen: 9,
	king: 100,
};

/** Conventional material value used for Most-Victim/Least-Attacker ranking. */
export function pieceValue(role: Role): number {
	return PIECE_VALUES[role];
}
