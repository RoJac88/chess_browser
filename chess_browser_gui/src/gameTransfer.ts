export const GAME_TRANSFER_MIME = "application/x-chess-browser-games";

import type { GameSelector } from "./commands";

export interface GameTransferSource {
	sourceKind: "chess_browser" | "pgn" | "clipboard" | "chessbase";
	sourcePath: string;
	sourcePane: "system" | "app" | null;
	sourceIds: number[];
	allGames: boolean;
	/** All-matching selection descriptor for cbdb sources. */
	selector?: GameSelector | null;
	sourceName: string;
	count: number;
}

export interface GameTransferPayload {
	version: 1;
	sources: GameTransferSource[];
}

export interface GameTransferDestination {
	kind: "chess_browser" | "pgn" | "clipboard" | "chessbase";
	path: string;
	pane: "system" | "app" | null;
	name: string;
}

function setDragData(e: DragEvent, mime: string, value: string): void {
	e.dataTransfer?.setData(mime, value);
}

function getDragData(e: DragEvent, mime: string): string | null {
	return e.dataTransfer?.getData(mime) ?? null;
}

export function hasGameTransfer(e: DragEvent): boolean {
	return !!e.dataTransfer?.types.includes(GAME_TRANSFER_MIME);
}

export function hasFileMove(e: DragEvent): boolean {
	return !!e.dataTransfer?.types.includes(FILE_MOVE_MIME);
}

export function setGameTransfer(
	e: DragEvent,
	payload: GameTransferPayload,
): void {
	setDragData(e, GAME_TRANSFER_MIME, JSON.stringify(payload));
	setDragData(e, "text/plain", "Chess Browser game selection");
	if (e.dataTransfer) e.dataTransfer.effectAllowed = "copy";
}

export function readGameTransfer(e: DragEvent): GameTransferPayload | null {
	const raw = getDragData(e, GAME_TRANSFER_MIME);
	if (!raw) return null;
	try {
		const value = JSON.parse(raw) as Partial<GameTransferPayload>;
		if (
			value.version !== 1 ||
			!Array.isArray(value.sources) ||
			value.sources.length === 0
		)
			return null;
		if (
			value.sources.some(
				(source) =>
					!source ||
					!Array.isArray(source.sourceIds) ||
					source.sourceIds.some((id) => !Number.isInteger(id)) ||
					(source.sourceKind !== "chess_browser" &&
						source.sourceKind !== "pgn" &&
						source.sourceKind !== "clipboard" &&
						source.sourceKind !== "chessbase"),
			)
		)
			return null;
		return value as GameTransferPayload;
	} catch {
		return null;
	}
}

export const FILE_MOVE_MIME = "application/x-chess-browser-file-move";

export function setFileMove(e: DragEvent, paths: string[]): void {
	setDragData(e, FILE_MOVE_MIME, JSON.stringify(paths));
	if (e.dataTransfer && e.dataTransfer.effectAllowed === "copy") {
		e.dataTransfer.effectAllowed = "copyMove";
	}
}

export function readFileMovePaths(e: DragEvent): string[] | null {
	const raw = getDragData(e, FILE_MOVE_MIME);
	if (!raw) return null;
	try {
		const value = JSON.parse(raw) as unknown;
		if (!Array.isArray(value)) return null;
		const paths = value.filter(
			(path): path is string => typeof path === "string" && path.length > 0,
		);
		return paths.length > 0 ? paths : null;
	} catch {
		return null;
	}
}
