export function plyToMoveNumber(ply: number): number {
	return Math.floor((ply - 1) / 2) + 1;
}

export function pathsMatch(a: number[], b: number[]): boolean {
	if (a.length !== b.length) return false;
	for (let i = 0; i < a.length; i++) if (a[i] !== b[i]) return false;
	return true;
}

/** Extract move number from FEN (6th field handling for edge). */
export function fenMoveNumber(fen: string): number | null {
	const parts = fen.split(" ");
	// FEN: pieces active castling enpassant halfmove fullmove
	const fullmove = parts[5] ?? parts[4];
	const n = Number.parseInt(fullmove ?? "", 10);
	return Number.isFinite(n) ? n : null;
}
