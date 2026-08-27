import type { NotationStyle } from "../types";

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

export function formatSan(san: string, style: NotationStyle): string {
	if (style !== "figurine") return san;
	return san.replace(/[KQRBN]/g, renderFigurine);
}
