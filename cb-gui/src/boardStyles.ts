import { convertFileSrc } from "@tauri-apps/api/core";
import { getConfigDirectory } from "./commands";
import type { BoardStyleConfig, Config, PieceSetConfig } from "./types";
import { showError } from "./notify";

const STYLE_ELEMENT_ID = "chess-browser-custom-board-styles";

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

function isWrappedUrl(value: string): boolean {
	return /^url\s*\(/i.test(value.trim());
}

function isRemote(value: string): boolean {
	return /^(https?:|data:|blob:)/i.test(value.trim());
}

function isAbsolutePath(value: string): boolean {
	return value.startsWith("/") || /^[A-Za-z]:[\\/]/.test(value);
}

function unwrap(value: string): string {
	const trimmed = value.trim();
	if (!isWrappedUrl(trimmed)) return trimmed;
	return trimmed
		.slice(trimmed.indexOf("(") + 1, trimmed.lastIndexOf(")"))
		.trim()
		.replace(/^(['"])(.*)\1$/, "$2");
}

function resolveSource(value: string, configDirectory: string): string {
	const trimmed = unwrap(value);
	if (isRemote(trimmed)) return `url(${JSON.stringify(trimmed)})`;

	const path = isAbsolutePath(trimmed)
		? trimmed
		: `${configDirectory.replace(/[\\/]$/, "")}/${trimmed}`;
	return `url(${JSON.stringify(convertFileSrc(path))})`;
}

function sourceUrl(value: string, configDirectory: string): string {
	const trimmed = unwrap(value);
	return JSON.stringify(
		isRemote(trimmed)
			? trimmed
			: convertFileSrc(
					isAbsolutePath(trimmed)
						? trimmed
						: `${configDirectory.replace(/[\\/]$/, "")}/${trimmed}`,
				),
	);
}

function loadImage(value: string, configDirectory: string): Promise<void> {
	return new Promise((resolve, reject) => {
		const image = new Image();
		image.onload = () => resolve();
		image.onerror = () => reject(new Error("asset could not be loaded"));
		image.src = sourceUrl(value, configDirectory).replace(/^['"]|['"]$/g, "");
	});
}

function validColor(value: string | null): boolean {
	return value != null && CSS.supports("color", value);
}

function customPieceCss(set: PieceSetConfig, configDirectory: string): string {
	return PIECES.map(([key, selector]) => {
		const value = set[key];
		return `.cg-wrap piece.${selector} { background-image: ${resolveSource(value!, configDirectory)}; }`;
	}).join("\n");
}

function customBoardCss(board: BoardStyleConfig, configDirectory: string): string {
	const rules: string[] = [];
	if (board.background) {
		rules.push(
			`cg-board { background-image: ${resolveSource(board.background, configDirectory)}; background-size: ${board.backgroundSize ?? "cover"}; background-repeat: no-repeat; }`,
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
	for (const [square, value] of Object.entries(board.squares)) {
		rules.push(`cg-board square.${square} { background-image: ${resolveSource(value, configDirectory)}; }`);
	}
	return rules.join("\n");
}

async function validatePieceSet(
	set: PieceSetConfig,
	configDirectory: string,
): Promise<string | null> {
	for (const [key] of PIECES) {
		const value = set[key];
		if (!value) return `missing piece asset '${key}'`;
		try {
			await loadImage(value, configDirectory);
		} catch {
			return `piece asset '${key}' could not be loaded`;
		}
	}
	return null;
}

async function validateBoard(
	board: BoardStyleConfig,
	configDirectory: string,
): Promise<string | null> {
	if (!board.background && (!validColor(board.light) || !validColor(board.dark))) {
		return "board must define a valid background or valid light and dark colors";
	}
	if (board.background) {
		try {
			await loadImage(board.background, configDirectory);
		} catch {
			return "board background could not be loaded";
		}
	}
	for (const [square, value] of Object.entries(board.squares)) {
		if (!/^[a-h][1-8]$/.test(square)) return `invalid square '${square}'`;
		try {
			await loadImage(value, configDirectory);
		} catch {
			return `board asset '${square}' could not be loaded`;
		}
	}
	return null;
}

function setCustomCss(css: string): void {
	document.getElementById(STYLE_ELEMENT_ID)?.remove();
	if (!css) return;
	const element = document.createElement("style");
	element.id = STYLE_ELEMENT_ID;
	element.textContent = css;
	document.head.appendChild(element);
}

export async function applyBoardStyles(config: Config): Promise<void> {
	const configDirectory = await getConfigDirectory();
	const pieceName = config.pieceSet ?? "cburnett";
	const boardName = config.boardStyle ?? "brown";
	const pieceSet = config.pieceSets?.[pieceName];
	const board = config.boards?.[boardName];
	const errors: string[] = [];
	let css = "";

	if (pieceSet && !pieceSet.builtin) {
		const error = await validatePieceSet(pieceSet, configDirectory);
		if (error) errors.push(`Piece set '${pieceName}': ${error}; using cburnett.`);
		else css += customPieceCss(pieceSet, configDirectory);
	}
	if (board && !board.builtin) {
		const error = await validateBoard(board, configDirectory);
		if (error) errors.push(`Board style '${boardName}': ${error}; using brown.`);
		else css += customBoardCss(board, configDirectory);
	}

	setCustomCss(css);
	if (errors.length > 0) {
		showError("Board style fallback", errors.join("\n"));
	}
}
