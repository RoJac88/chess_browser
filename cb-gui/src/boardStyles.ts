import { resolveConfigAsset } from "./commands";
import { showError } from "./notify";
import type { BoardStyleConfig, Config, PieceSetConfig } from "./types";

const STYLE_ELEMENT_ID = "chess-browser-custom-board-styles";
const BUILTIN_PIECE_SETS = new Set([
	"cburnett",
	"alpha",
	"chessbase",
	"companion",
	"fresca",
	"merida",
]);
const BUILTIN_BOARD_STYLES = new Set([
	"brown",
	"blue-marble",
	"green-plastic",
	"maple",
	"metal",
	"wood",
]);
const BUNDLED_BOARD_STYLES: Record<string, BoardStyleConfig> = {
	"blue-marble": {
		builtin: null,
		background: "/boards/blue-marble.jpg",
		backgroundSize: "cover",
		light: null,
		dark: null,
		squares: {},
	},
	"green-plastic": {
		builtin: null,
		background: "/boards/green-plastic.png",
		backgroundSize: "cover",
		light: null,
		dark: null,
		squares: {},
	},
	maple: {
		builtin: null,
		background: "/boards/maple.jpg",
		backgroundSize: "cover",
		light: null,
		dark: null,
		squares: {},
	},
	metal: {
		builtin: null,
		background: "/boards/metal.jpg",
		backgroundSize: "cover",
		light: null,
		dark: null,
		squares: {},
	},
	wood: {
		builtin: null,
		background: "/boards/wood.jpg",
		backgroundSize: "cover",
		light: null,
		dark: null,
		squares: {},
	},
};
const BUNDLED_PIECE_SETS: Record<string, PieceSetConfig> = {
	alpha: bundledPieceSet("alpha", "svg"),
	chessbase: bundledPieceSet("chessbase", "png"),
	companion: bundledPieceSet("companion", "svg"),
	fresca: bundledPieceSet("fresca", "svg"),
	merida: bundledPieceSet("merida", "svg"),
};

export interface StyleApplyResult {
	applied: boolean;
	pieceSet: string;
	boardStyle: string;
	diagnostics: string[];
}

const PIECES: Array<[keyof PieceSetConfig, string]> = [
	["wp", "pawn.white"],
	["wn", "knight.white"],
	["wb", "bishop.white"],
	["wr", "rook.white"],
	["wq", "queen.white"],
	["wk", "king.white"],
	["bp", "pawn.black"],
	["bn", "knight.black"],
	["bb", "bishop.black"],
	["br", "rook.black"],
	["bq", "queen.black"],
	["bk", "king.black"],
];

function bundledPieceSet(name: string, extension: string): PieceSetConfig {
	return {
		builtin: null,
		wp: `/piece/${name}/wP.${extension}`,
		wn: `/piece/${name}/wN.${extension}`,
		wb: `/piece/${name}/wB.${extension}`,
		wr: `/piece/${name}/wR.${extension}`,
		wq: `/piece/${name}/wQ.${extension}`,
		wk: `/piece/${name}/wK.${extension}`,
		bp: `/piece/${name}/bP.${extension}`,
		bn: `/piece/${name}/bN.${extension}`,
		bb: `/piece/${name}/bB.${extension}`,
		br: `/piece/${name}/bR.${extension}`,
		bq: `/piece/${name}/bQ.${extension}`,
		bk: `/piece/${name}/bK.${extension}`,
	};
}

function isWrappedUrl(value: string): boolean {
	return /^url\s*\(/i.test(value.trim());
}

function isRemote(value: string): boolean {
	return /^(https?:|data:|blob:)/i.test(value.trim());
}

function unwrap(value: string): string {
	const trimmed = value.trim();
	if (!isWrappedUrl(trimmed)) return trimmed;
	return trimmed
		.slice(trimmed.indexOf("(") + 1, trimmed.lastIndexOf(")"))
		.trim()
		.replace(/^(['"])(.*)\1$/, "$2");
}

async function resolveAsset(value: string): Promise<string> {
	const trimmed = unwrap(value);
	if (isRemote(trimmed)) return trimmed;
	if (trimmed.startsWith("/boards/") || trimmed.startsWith("/piece/")) {
		return new URL(trimmed, document.baseURI).toString();
	}
	return resolveConfigAsset(trimmed);
}

function loadImage(source: string): Promise<void> {
	return new Promise((resolve, reject) => {
		const image = new Image();
		image.onload = () => resolve();
		image.onerror = () => reject(new Error("asset could not be loaded"));
		image.src = source;
	});
}

function validColor(value: string | null): boolean {
	return value != null && CSS.supports("color", value);
}

function cssImage(source: string): string {
	return `url(${JSON.stringify(source)})`;
}

function customPieceCss(set: Record<string, string>): string {
	return PIECES.map(([key, selector]) => {
		return `.cg-wrap piece.${selector} { background-image: ${cssImage(set[key])}; }`;
	}).join("\n");
}

function customBoardCss(
	board: BoardStyleConfig,
	background: string | null,
	squares: Record<string, string>,
): string {
	const rules: string[] = [];
	if (background) {
		rules.push(
			`cg-board { background-image: ${cssImage(background)}; background-size: ${board.backgroundSize ?? "cover"}; background-repeat: no-repeat; }`,
		);
	} else if (board.light && board.dark) {
		rules.push(`cg-board { background-color: ${board.light}; }`);
		const darkSquares: string[] = [];
		for (let rank = 1; rank <= 8; rank++) {
			for (let file = 0; file < 8; file++) {
				if ((rank + file) % 2 === 1) {
					darkSquares.push(`${String.fromCharCode(97 + file)}${rank}`);
				}
			}
		}
		rules.push(
			`${darkSquares.map((square) => `cg-board square.${square}`).join(", ")} { background-color: ${board.dark}; }`,
		);
	}
	for (const [square, value] of Object.entries(squares)) {
		rules.push(
			`cg-board square.${square} { background-image: ${cssImage(value)}; }`,
		);
	}
	return rules.join("\n");
}

async function resolvePieceSet(
	set: PieceSetConfig,
): Promise<{ sources: Record<string, string> | null; error: string | null }> {
	const sources: Record<string, string> = {};
	for (const [key] of PIECES) {
		const value = set[key];
		if (!value) return { sources: null, error: `missing piece asset '${key}'` };
		try {
			const source = await resolveAsset(value);
			await loadImage(source);
			sources[key] = source;
		} catch (error) {
			const reason = error instanceof Error ? error.message : String(error);
			return {
				sources: null,
				error: `piece asset '${key}' could not be loaded: ${reason}`,
			};
		}
	}
	return { sources, error: null };
}

async function validateBoard(board: BoardStyleConfig): Promise<{
	background: string | null;
	squares: Record<string, string> | null;
	error: string | null;
}> {
	if (
		!board.background &&
		(!validColor(board.light) || !validColor(board.dark))
	) {
		return {
			background: null,
			squares: null,
			error:
				"board must define a valid background or valid light and dark colors",
		};
	}
	let background: string | null = null;
	if (board.background) {
		try {
			background = await resolveAsset(board.background);
			await loadImage(background);
		} catch (error) {
			const reason = error instanceof Error ? error.message : String(error);
			return {
				background: null,
				squares: null,
				error: `board background could not be loaded: ${reason}`,
			};
		}
	}
	const squares: Record<string, string> = {};
	for (const [square, value] of Object.entries(board.squares)) {
		if (!/^[a-h][1-8]$/.test(square)) {
			return {
				background: null,
				squares: null,
				error: `invalid square '${square}'`,
			};
		}
		try {
			const source = await resolveAsset(value);
			await loadImage(source);
			squares[square] = source;
		} catch (error) {
			const reason = error instanceof Error ? error.message : String(error);
			return {
				background: null,
				squares: null,
				error: `board asset '${square}' could not be loaded: ${reason}`,
			};
		}
	}
	return { background, squares, error: null };
}

function setCustomCss(css: string): void {
	document.getElementById(STYLE_ELEMENT_ID)?.remove();
	if (!css) return;
	const element = document.createElement("style");
	element.id = STYLE_ELEMENT_ID;
	element.textContent = css;
	document.head.appendChild(element);
}

export async function applyBoardStyles(
	config: Config,
): Promise<StyleApplyResult> {
	const pieceName = config.pieceSet;
	const boardName = config.boardStyle;
	const pieceSet =
		config.pieceSets?.[pieceName] ?? BUNDLED_PIECE_SETS[pieceName];
	const board = config.boards?.[boardName] ?? BUNDLED_BOARD_STYLES[boardName];
	const errors: string[] = [];
	let css = "";
	if (!pieceSet && !BUILTIN_PIECE_SETS.has(pieceName)) {
		errors.push(`Piece set '${pieceName}' is not defined; using cburnett.`);
	}
	if (!board && !BUILTIN_BOARD_STYLES.has(boardName)) {
		errors.push(`Board style '${boardName}' is not defined; using brown.`);
	}

	if (pieceSet && !pieceSet.builtin) {
		const result = await resolvePieceSet(pieceSet);
		if (result.error)
			errors.push(`Piece set '${pieceName}': ${result.error}; using cburnett.`);
		else css += customPieceCss(result.sources!);
	}
	if (board && !board.builtin) {
		const result = await validateBoard(board);
		if (result.error)
			errors.push(`Board style '${boardName}': ${result.error}; using brown.`);
		else css += customBoardCss(board, result.background, result.squares!);
	}

	setCustomCss(css);
	if (errors.length > 0) {
		showError("Board style fallback", errors.join("\n"));
	}
	return {
		applied: errors.length === 0,
		pieceSet:
			pieceSet &&
			!errors.some((error) => error.startsWith(`Piece set '${pieceName}'`))
				? pieceName
				: "cburnett",
		boardStyle:
			board &&
			!errors.some((error) => error.startsWith(`Board style '${boardName}'`))
				? boardName
				: "brown",
		diagnostics: errors,
	};
}
