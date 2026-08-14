const NAG_SYMBOLS: Record<number, string> = {
	1: "!",
	2: "?",
	3: "!!",
	4: "??",
	5: "!?",
	6: "?!",
	7: "\u25A1",
	10: "=",
	13: "\u221E",
	14: "\u2A72",
	15: "\u2A71",
	16: "\u00B1",
	17: "\u2213",
	18: "+\u2212",
	19: "\u2212+",
};

export function nagSymbolStr(nag: number): string {
	return NAG_SYMBOLS[nag] ?? "";
}

export function hasNagSymbol(nag: number): boolean {
	return nagSymbolStr(nag) !== "";
}
