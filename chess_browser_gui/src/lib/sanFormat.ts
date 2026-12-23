import type { NotationStyle } from "../commands";

const FIGURINES: Record<string, string> = {
	K: "\u265A",
	Q: "\u265B",
	R: "\u265C",
	B: "\u265D",
	N: "\u265E",
};

function renderFigurine(match: string): string {
	return FIGURINES[match];
}

/** Appends the standard check (`+`) / checkmate (`#`) suffix to a bare SAN. */
export function sanWithSuffix(
	san: string,
	isCheck: boolean,
	isCheckmate: boolean,
): string {
	if (isCheckmate) return `${san}#`;
	if (isCheck) return `${san}+`;
	return san;
}

export function formatSan(san: string, style: NotationStyle): string {
	if (style !== "figurine") return san;
	return san.replace(/[KQRBN]/g, renderFigurine);
}

/**
 * Renders a SAN move sequence played from `fen` (an engine line), numbered
 * from that position's own move: `12.Nf3 Nc6 13.Bb5`, or `12...Nc6 13.Bb5`
 * when Black moves first. A FEN without side-to-move or move-number fields
 * counts as White to move on move 1.
 */
export function formatSanLine(
	sans: string[],
	fen: string,
	style: NotationStyle,
): string {
	const fields = fen.split(" ");
	const fullmove = Number.parseInt(fields[5] ?? "", 10) || 1;
	let ply = (fullmove - 1) * 2 + (fields[1] === "b" ? 1 : 0);
	return sans
		.map((san, index) => {
			const rendered = formatSan(san, style);
			const moveNumber = Math.floor(ply / 2) + 1;
			const whiteMove = ply % 2 === 0;
			ply += 1;
			if (whiteMove) return `${moveNumber}.${rendered}`;
			return index === 0 ? `${moveNumber}...${rendered}` : rendered;
		})
		.join(" ");
}
