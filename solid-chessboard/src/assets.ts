import type { AssetsConfig, PieceKey } from "./types";

export const PIECE_KEYS: readonly PieceKey[] = [
	"wp",
	"wn",
	"wb",
	"wr",
	"wq",
	"wk",
	"bp",
	"bn",
	"bb",
	"br",
	"bq",
	"bk",
];

/** PieceKey → asset filename stem, e.g. "wp" → "wP". */
const PIECE_FILE_STEMS: Record<PieceKey, string> = {
	wp: "wP",
	wn: "wN",
	wb: "wB",
	wr: "wR",
	wq: "wQ",
	wk: "wK",
	bp: "bP",
	bn: "bN",
	bb: "bB",
	br: "bR",
	bq: "bQ",
	bk: "bK",
};

/**
 * Resolves concrete piece image URLs from the assets config: explicit
 * `pieceUrls` win over the `/piece/<set>/<c><L>.<ext>` convention.
 */
export function resolvePieceUrls(
	assets: AssetsConfig | undefined,
): Partial<Record<PieceKey, string>> {
	const urls: Partial<Record<PieceKey, string>> = {};
	if (!assets) return urls;
	for (const key of PIECE_KEYS) {
		const explicit = assets.pieceUrls?.[key];
		if (explicit) {
			urls[key] = explicit;
		} else if (assets.pieceSet) {
			urls[key] = `/piece/${assets.pieceSet}/${PIECE_FILE_STEMS[key]}.${
				assets.pieceSetExtension ?? "svg"
			}`;
		}
	}
	return urls;
}
