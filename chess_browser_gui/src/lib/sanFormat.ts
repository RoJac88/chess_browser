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
