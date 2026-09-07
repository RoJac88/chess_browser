import type { ClipboardPaneKind, DbKind, GameFilter } from "../commands";

export type AppFormat = DbKind | "clipboard";

export interface GameViewerParams {
	dbPath: string;
	gameId: number;
	format: AppFormat;
	pane?: ClipboardPaneKind;
	/** localStorage key of the games playlist built by the database pane. */
	playlistKey?: string;
}

export interface NewGameViewerParams {
	dbPath: string;
	format: AppFormat;
	pane?: ClipboardPaneKind;
}

export interface DatabaseWindowParams {
	dbPath: string;
	dbName: string;
	kind: AppFormat;
	pane?: ClipboardPaneKind;
	initialFilter?: GameFilter;
}

export function getFormat(search = window.location.search): AppFormat {
	const format = new URLSearchParams(search).get("format");
	return format === "chessbase"
		? "chessbase"
		: format === "pgn"
			? "pgn"
			: format === "clipboard"
				? "clipboard"
				: "chess_browser";
}

export function getGameViewerParams(
	search = window.location.search,
): GameViewerParams | null {
	const params = new URLSearchParams(search);
	const gameId = params.get("game");
	if (!gameId) return null;
	const format = getFormat(search);
	if (format === "clipboard") {
		const pane = params.get("pane") === "app" ? "app" : "system";
		return { dbPath: "", gameId: parseInt(gameId, 10), format, pane };
	}
	const dbPath = params.get("db");
	if (dbPath) {
		const playlistKey = params.get("playlist") ?? undefined;
		return { dbPath, gameId: parseInt(gameId, 10), format, playlistKey };
	}
	return null;
}

export function getNewGameViewerParams(
	search = window.location.search,
): NewGameViewerParams | null {
	const params = new URLSearchParams(search);
	if (params.get("new") !== "1") return null;
	const format = getFormat(search);
	if (format === "clipboard") {
		const pane = params.get("pane") === "app" ? "app" : "system";
		return { dbPath: "", format, pane };
	}
	const dbPath = params.get("db");
	if (dbPath) {
		return { dbPath, format };
	}
	return null;
}

export function getDatabaseWindowParams(
	search = window.location.search,
): DatabaseWindowParams | null {
	const params = new URLSearchParams(search);
	const format = getFormat(search);
	if (format === "clipboard") {
		if (!params.get("game") && params.get("new") !== "1") {
			return { dbPath: "", dbName: "Clipboard", kind: "clipboard" };
		}
		return null;
	}
	const dbPath = params.get("db");
	if (dbPath && !params.get("game")) {
		const dbName = dbPath.split(/[\\/]/).pop() ?? dbPath;
		let initialFilter: GameFilter | undefined;
		const boardMode = params.get("boardMode");
		const boardFen = params.get("boardFen");
		if (boardMode === "exact" && boardFen) {
			initialFilter = { boardMode: "exact", boardFen };
		}
		return { dbPath, dbName, kind: format, initialFilter };
	}
	return null;
}

export type WindowKind = "main" | "database" | "game";

export function getWindowKind(search = window.location.search): WindowKind {
	const params = new URLSearchParams(search);
	if (params.get("game") || params.get("new") === "1") return "game";
	if (params.get("db") || params.get("format") === "clipboard")
		return "database";
	return "main";
}
