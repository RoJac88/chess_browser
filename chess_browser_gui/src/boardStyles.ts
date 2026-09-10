import type { BoardStyleConfig, Config, PieceSetConfig } from "./commands";
import { extractError, resolveConfigAsset } from "./commands";
import { showError } from "./notify";

const STYLE_ELEMENT_ID = "chess-browser-custom-board-styles";
// Increments per applyBoardStyles invocation; a slower earlier apply must
// not overwrite the CSS written by a newer one (rapid style changes).
let applySequence = 0;
const FALLBACK_PIECE_SET = "companion";
const FALLBACK_BOARD_STYLE = "maple";
const BUILTIN_BOARD_STYLES = new Set([
	"brown",
	"blue-marble",
	"maple",
	"metal",
	"wood",
	"slate",
	"navy",
	"teal",
	"burgundy",
	"lichess-blue",
	"lichess-gray",
	"green",
	"linen",
	"theme",
]);
function bundledSolid(light: string, dark: string): BoardStyleConfig {
	return {
		builtin: null,
		background: null,
		backgroundSize: null,
		light,
		dark,
		squares: {},
	};
}
const BUNDLED_BOARD_STYLES: Record<string, BoardStyleConfig> = {
	"blue-marble": {
		builtin: null,
		background: "/boards/blue-marble.jpg",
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
	slate: bundledSolid("#E2E8EE", "#5F7D95"),
	navy: bundledSolid("#D9E4F5", "#334E7A"),
	teal: bundledSolid("#D3E8E4", "#2C7A74"),
	burgundy: bundledSolid("#ECD9D9", "#78363E"),
	"lichess-blue": bundledSolid("#DEE3E6", "#8CA2AD"),
	"lichess-gray": bundledSolid("#E8E8E8", "#7D7D7D"),
	green: bundledSolid("#FFFFDD", "#86A666"),
	linen: {
		builtin: null,
		background: "/boards/linen.svg",
		backgroundSize: "cover",
		light: null,
		dark: null,
		squares: {},
	},
	// Theme-adaptive board: square colors resolve from the active UI theme
	// (`themes.ts` maps snake_case theme keys to kebab-case CSS variables),
	// so the board tracks light/dark theme switches with no JS.
	theme: bundledSolid("var(--color-bg-surface)", "var(--color-selection-bg)"),
};
const BUNDLED_PIECE_SETS: Record<string, PieceSetConfig> = {
	alpha: bundledPieceSet("alpha", "svg"),
	cburnett: bundledPieceSet("cburnett", "svg"),
	chessbase: bundledPieceSet("chessbase", "png"),
	classic: bundledPieceSet("classic", "png"),
	companion: bundledPieceSet("companion", "svg"),
	diagram: bundledPieceSet("diagram", "png"),
	dyche: bundledPieceSet("dyche", "png"),
	fresca: bundledPieceSet("fresca", "svg"),
	leipzig: bundledPieceSet("leipzig", "png"),
	merida: bundledPieceSet("merida", "svg"),
	neo: bundledPieceSet("neo", "png"),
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
	// `var(--theme-token)` references (used by the `theme` board) resolve
	// against the active UI theme at computed-value time; accept them
	// without asking CSS.supports, whose var() handling varies by engine.
	if (value != null && /^var\s*\(\s*--[\w-]+\s*\)$/.test(value.trim())) {
		return true;
	}
	return value != null && CSS.supports("color", value);
}

function cssImage(source: string): string {
	return `url(${JSON.stringify(source)})`;
}

/** solid-chessboard consumes piece images via CSS custom properties. */
function customPieceCss(set: Record<string, string>): string {
	return `:root {\n${PIECES.map(([key]) => `  --scg-piece-${key}: ${cssImage(set[key])};`).join("\n")}\n}`;
}

function customBoardCss(
	board: BoardStyleConfig,
	background: string | null,
	squares: Record<string, string>,
): string {
	const rules: string[] = [];
	if (background) {
		// Full-board image: the checker squares must stay transparent beneath it.
		rules.push(
			`:root { --scg-board-bg: ${cssImage(background)}; --scg-board-bg-size: ${board.backgroundSize ?? "cover"}; --scg-board-dark: transparent; }`,
		);
	} else if (board.light && board.dark) {
		rules.push(
			`:root { --scg-board-light: ${board.light}; --scg-board-dark: ${board.dark}; }`,
		);
	}
	for (const [square, value] of Object.entries(squares)) {
		rules.push(
			`.scg-square[data-square="${square}"] { background-image: ${cssImage(value)}; }`,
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
			const reason = extractError(error).message;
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
			const reason = extractError(error).message;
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
			const reason = extractError(error).message;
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

async function resolvePieceCss(set: PieceSetConfig): Promise<string | null> {
	const result = await resolvePieceSet(set);
	if (result.error) return null;
	return customPieceCss(result.sources!);
}

export async function applyBoardStyles(
	config: Config,
): Promise<StyleApplyResult> {
	const sequence = ++applySequence;
	const pieceName = config.pieceSet;
	const boardName = config.boardStyle;
	// A piece set stored as a `builtin` entry has no concrete piece paths (e.g.
	// `[piece_sets.cburnett] builtin = "cburnett"`), so resolve it from the
	// bundled catalog exactly like the board path resolves `!builtin` styles.
	const configuredPieceSet = config.pieceSets?.[pieceName];
	const pieceSet =
		pieceName &&
		(configuredPieceSet && !configuredPieceSet.builtin
			? configuredPieceSet
			: BUNDLED_PIECE_SETS[pieceName]);
	const board = config.boards?.[boardName] ?? BUNDLED_BOARD_STYLES[boardName];
	const errors: string[] = [];
	let css = "";
	if (!pieceSet) {
		errors.push(
			`Piece set '${pieceName}' is not defined; using ${FALLBACK_PIECE_SET}.`,
		);
	}
	if (!board && !BUILTIN_BOARD_STYLES.has(boardName)) {
		errors.push(
			`Board style '${boardName}' is not defined; using ${FALLBACK_BOARD_STYLE}.`,
		);
	}

	// solid-chessboard has no built-in piece images: the resolved set is always
	// emitted (falling back to companion), builtin or custom.
	if (pieceSet) {
		const pieceCss = await resolvePieceCss(pieceSet);
		if (pieceCss === null) {
			errors.push(
				`Piece set '${pieceName}': could not be loaded; using ${FALLBACK_PIECE_SET}.`,
			);
		} else {
			css += pieceCss;
		}
	}
	if (!css) {
		const fallbackCss = await resolvePieceCss(
			BUNDLED_PIECE_SETS[FALLBACK_PIECE_SET],
		);
		if (fallbackCss !== null) css += fallbackCss;
	}
	if (board && !board.builtin) {
		const result = await validateBoard(board);
		if (result.error)
			errors.push(
				`Board style '${boardName}': ${result.error}; using ${FALLBACK_BOARD_STYLE}.`,
			);
		else css += customBoardCss(board, result.background, result.squares!);
	}

	const result: StyleApplyResult = {
		applied: errors.length === 0,
		pieceSet:
			pieceSet &&
			!errors.some((error) => error.startsWith(`Piece set '${pieceName}'`))
				? pieceName
				: FALLBACK_PIECE_SET,
		boardStyle:
			board &&
			!errors.some((error) => error.startsWith(`Board style '${boardName}'`))
				? boardName
				: FALLBACK_BOARD_STYLE,
		diagnostics: errors,
	};

	// A newer invocation superseded this one; skip the write so a slow
	// earlier apply cannot clobber the newer state.
	if (sequence !== applySequence) return result;

	setCustomCss(css);
	if (errors.length > 0) {
		showError("Board style fallback", errors.join("\n"));
	}
	return result;
}
