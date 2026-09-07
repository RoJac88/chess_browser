import { commands as gen } from "../bindings";
import { annotatedGameFromTree } from "../lib/annotations";
import { fromResult } from "./error";
import { toTagsDto, toTransferSourceDto } from "./mappings";
import type {
	AnnotatedGameDto,
	AnnotatedMoveDto,
	CopyGameRequest,
	GameTagsView,
	GameViewData,
	IngestReport,
	PasteMode,
	PasteOutcome,
	PasteResolveResult,
	TransferInspection,
	TransferSourceCommand,
} from "./types";

/**
 * Serialises the current game tree into the DTO the backend save/copy/paste
 * commands accept. Pure passthrough of `lib/annotations` (kept here so
 * callers have one import for everything IPC-shaped).
 */
export function treeToAnnotations(
	initialComment: string | null,
	initialTags: GameViewData["initial_tags"],
	tree: GameViewData["tree"],
): AnnotatedGameDto {
	return annotatedGameFromTree(initialComment, initialTags, tree);
}

export function copyGamePgn(
	dbPath: string,
	format: "chess_browser" | "pgn",
	newGame: boolean,
	req: CopyGameRequest,
): Promise<string> {
	return fromResult(gen.copyGamePgn(dbPath, format, newGame, req));
}

export function applyPasteGame(req: {
	gameId: number;
	initialFen: string;
	initialComment: string | null;
	initialTags: GameViewData["initial_tags"];
	annotations: AnnotatedMoveDto[];
	tags: GameTagsView;
	pgn: string;
	mode?: PasteMode;
}): Promise<PasteOutcome> {
	return fromResult(
		gen.applyPasteGame({
			gameId: req.gameId,
			initialFen: req.initialFen,
			initialComment: req.initialComment,
			initialTags: req.initialTags,
			annotations: req.annotations,
			tags: toTagsDto(req.tags),
			pgn: req.pgn,
			mode: req.mode ?? null,
		}),
	);
}

export function pasteFromClipboard(
	path: string,
	format: string,
	osText: string,
): Promise<PasteResolveResult> {
	return fromResult(gen.pasteFromClipboard(path, format, osText), {
		silent: true,
	});
}

export function pasteGamesAppClipboard(
	path: string,
	format: string,
): Promise<IngestReport> {
	return fromResult(gen.pasteGamesAppClipboard(path, format), { silent: true });
}

export function pasteGamesBoth(
	path: string,
	format: string,
	osText: string,
): Promise<IngestReport> {
	return fromResult(gen.pasteGamesBoth(path, format, osText), { silent: true });
}

export function pasteGames(
	path: string,
	format: string,
	pgn: string,
): Promise<IngestReport> {
	return fromResult(gen.pasteGames(path, format, pgn), { silent: true });
}

export function inspectGameTransfer(
	sources: TransferSourceCommand[],
): Promise<TransferInspection[]> {
	return fromResult(gen.inspectGameTransfer(sources.map(toTransferSourceDto)), {
		silent: true,
	});
}
