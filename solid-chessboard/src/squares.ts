import type { Color, Square } from "./types";

export const FILES = ["a", "b", "c", "d", "e", "f", "g", "h"] as const;

/** All 64 squares in a1 → h8 order. */
export const SQUARES: readonly Square[] = FILES.flatMap((file) =>
	["1", "2", "3", "4", "5", "6", "7", "8"].map((rank) => file + rank),
);

/** Square name from 0-based file/rank; both must be within 0–7. */
export function square(file: number, rank: number): Square {
	return `${FILES[file]}${rank + 1}`;
}

/** 0-based file of a square, e.g. "a1" → 0. */
export function fileOf(sq: Square): number {
	return sq.charCodeAt(0) - 97;
}

/** 0-based rank of a square counted from white's side, e.g. "a1" → 0. */
export function rankOf(sq: Square): number {
	return sq.charCodeAt(1) - 49;
}

/** True when the square is dark (a1 is dark). */
export function isDarkSquare(file: number, rank: number): boolean {
	return (file + rank) % 2 === 0;
}

/**
 * CSS `translate` (in % of the element's own size) placing a 12.5%-sized
 * element on its square for the given orientation.
 */
export function squareTransform(
	orientation: Color,
	file: number,
	rank: number,
): string {
	const x = orientation === "white" ? file : 7 - file;
	const y = orientation === "white" ? 7 - rank : rank;
	return `translate(${x * 100}%, ${y * 100}%)`;
}
