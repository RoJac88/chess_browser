import { read as fenRead } from "./fen";
import { SQUARES } from "./squares";
import type { Dests, HeumasSuggester, Square } from "./types";

const SQUARE_ORDER = new Map<string, number>(
	SQUARES.map((sq, index) => [sq, index]),
);

function byBoardOrder(a: Square, b: Square): number {
	return (SQUARE_ORDER.get(a) ?? 0) - (SQUARE_ORDER.get(b) ?? 0);
}

/**
 * Deterministic mock suggester for tests and demos, standing in for the real
 * engine-backed suggester (Rust core via Tauri/WASM).
 *
 * Ranking is rules-free: captures first (a dest is a capture when the FEN
 * holds an opposite-colored piece there), then quiet moves; both groups keep
 * stable board order. `square` queries return every mover piece that reaches
 * the pressed square, in board order (capture-ness is uniform there).
 */
export function createMockSuggester(
	dests: () => Dests | undefined,
): HeumasSuggester {
	return (query, context) => {
		const allDests = dests();
		if (!allDests) return [];
		if (query.kind === "piece") {
			const targets = rankByCapture(
				query.square,
				allDests.get(query.square) ?? [],
				context.fen,
			);
			return targets.map((dest) => ({ orig: query.square, dest }));
		}
		const origs: Square[] = [];
		for (const sq of SQUARES) {
			if (allDests.get(sq)?.includes(query.square)) origs.push(sq);
		}
		return origs.map((orig) => ({ orig, dest: query.square }));
	};
}

function rankByCapture(orig: Square, targets: Square[], fen: string): Square[] {
	const board = fenRead(fen);
	const moverColor = board[orig]?.color;
	const isCapture = (dest: Square): boolean => {
		const target = board[dest];
		return (
			target !== undefined &&
			(moverColor === undefined || target.color !== moverColor)
		);
	};
	const captures = targets.filter(isCapture).sort(byBoardOrder);
	const quiet = targets.filter((dest) => !isCapture(dest)).sort(byBoardOrder);
	return [...captures, ...quiet];
}
