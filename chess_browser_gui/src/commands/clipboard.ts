import { readText, writeText } from "@tauri-apps/plugin-clipboard-manager";
import { commands as gen } from "../bindings";
import { fromRaw, fromResult } from "./error";
import { toSelectorDto, toTagsDto } from "./mappings";
import type {
	AnnotatedMoveDto,
	ClipboardMove,
	ClipboardPaneKind,
	ClipboardSource,
	ClipboardWriteBack,
	CopyGameRequest,
	GameSelector,
	GameTagsView,
	GameViewData,
} from "./types";

export function readClipboardText(): Promise<string> {
	return readText();
}

export function writeClipboardText(text: string): Promise<void> {
	return writeText(text);
}

export function clipboardSystemList(): Promise<ClipboardSource> {
	return fromResult(gen.clipboardSystemList(), { silent: true });
}

export function getAppClipboardPath(): Promise<string> {
	return fromRaw(gen.getAppClipboardPath());
}

export function ensureAppClipboard(): Promise<void> {
	return fromResult(gen.ensureAppClipboard(), { silent: true }).then(() => {});
}

export function clipboardLoadGame(
	pane: ClipboardPaneKind,
	gameId: number,
): Promise<GameViewData> {
	return fromResult(gen.clipboardLoadGame(pane, gameId), { silent: true });
}

export function clipboardSaveGame(
	pane: ClipboardPaneKind,
	gameId: number,
	initialFen: string,
	initialComment: string | null,
	initialTags: GameViewData["initial_tags"],
	annotations: AnnotatedMoveDto[],
	tags: GameTagsView,
): Promise<ClipboardWriteBack> {
	return fromResult(
		gen.clipboardSaveGame(pane, gameId, {
			gameId,
			initialFen,
			initialComment,
			initialTags,
			annotations,
			tags: toTagsDto(tags),
		}),
	);
}

export function clipboardCreateGame(
	pane: ClipboardPaneKind,
	initialFen: string,
	initialComment: string | null,
	initialTags: GameViewData["initial_tags"],
	annotations: AnnotatedMoveDto[],
	tags: GameTagsView,
): Promise<number> {
	return fromResult(
		gen.clipboardCreateGame(pane, {
			initialFen,
			initialComment,
			initialTags,
			annotations,
			tags: toTagsDto(tags),
		}),
		{ silent: true },
	);
}

export function clipboardDeleteGames(
	pane: ClipboardPaneKind,
	ids: number[],
): Promise<number> {
	return fromResult(gen.clipboardDeleteGames(pane, ids), { silent: true });
}

export function clipboardMoveGames(
	sourcePane: ClipboardPaneKind,
	ids: number[],
): Promise<ClipboardMove> {
	// The backend command was always `clipboard_move`; codegen emits the
	// verbatim name, so no special-casing is needed anymore.
	return fromResult(gen.clipboardMove(sourcePane, ids), { silent: true });
}

export function clipboardCopyGame(
	pane: ClipboardPaneKind,
	gameId: number,
	req: CopyGameRequest,
): Promise<string> {
	return fromResult(gen.clipboardCopyGame(pane, gameId, req), { silent: true });
}

export function appendGamesToAppClipboard(
	path: string,
	format: "chess_browser" | "pgn" | "chessbase",
	selector: GameSelector,
): Promise<number> {
	return fromResult(
		gen.appendGamesToAppClipboard(path, format, toSelectorDto(selector)),
		{
			silent: true,
		},
	);
}

export function clearAppClipboard(): Promise<void> {
	return fromResult(gen.clearAppClipboard(), { silent: true }).then(() => {});
}
