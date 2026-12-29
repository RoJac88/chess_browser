import { commands as gen } from "../bindings";
import { fromRaw, fromResult } from "./error";
import { toGamesQuery, toSelectorDto, toTagsDto } from "./mappings";
import type {
	AnnotatedMoveDto,
	BookIndexStatus,
	BookPositionStats,
	CopyGamesPgnResult,
	Crosstable,
	DbCacheInfo,
	EntityEntry,
	GameFilter,
	GameRecord,
	GameSelector,
	GamesPage,
	GameTagsView,
	GameViewData,
	SelectionStats,
} from "./types";

export function openDatabase(path: string): Promise<void> {
	return fromResult(gen.openDatabase(path), { silent: true }).then(() => {});
}

export function queryGames(
	path: string,
	filter: GameFilter,
	offset: number,
	limit: number,
	sortColumn: keyof GameRecord,
	descending: boolean,
	includeTotal = true,
): Promise<GamesPage> {
	return fromResult(
		gen.queryGames(
			path,
			toGamesQuery(filter, offset, limit, sortColumn, descending, includeTotal),
		),
		{ silent: true },
	);
}

export function listPlayers(path: string): Promise<EntityEntry[]> {
	return fromResult(gen.listPlayers(path), { silent: true });
}

export function listEvents(path: string): Promise<EntityEntry[]> {
	return fromResult(gen.listEvents(path), { silent: true });
}

/** The crosstable of the tournament that a stored game belongs to. */
export function loadCrosstable(
	path: string,
	gameId: number,
): Promise<Crosstable> {
	return fromResult(gen.loadCrosstable(path, gameId), { silent: true });
}

/** Shared entity-cache state for a database path (properties dialog). */
export function dbCacheInfo(path: string): Promise<DbCacheInfo> {
	return fromRaw(gen.dbCacheInfo(path), { silent: true });
}

/**
 * Drops the shared entity cache for `path` and broadcasts
 * `db-cache-cleared`, which makes every window forget its JS snapshot and
 * reload an open pane of that database from fresh queries.
 */
export function clearDbCache(path: string): Promise<void> {
	return fromResult(gen.clearDbCache(path), { silent: true }).then(() => {});
}

export function loadGame(
	dbPath: string,
	gameId: number,
): Promise<GameViewData> {
	return fromResult(gen.loadGame(dbPath, gameId), { silent: true });
}

export function saveGame(
	dbPath: string,
	gameId: number,
	initialFen: string,
	initialComment: string | null,
	initialTags: GameViewData["initial_tags"],
	annotations: AnnotatedMoveDto[],
	tags: GameTagsView,
): Promise<void> {
	return fromResult(
		gen.saveGame(dbPath, {
			gameId,
			initialFen,
			initialComment,
			initialTags,
			annotations,
			tags: toTagsDto(tags),
		}),
		{ silent: true },
	).then(() => {});
}

export function newGameView(): Promise<GameViewData> {
	return fromResult(gen.newGameView(), { silent: true });
}

export function createGame(
	dbPath: string,
	initialFen: string,
	initialComment: string | null,
	initialTags: GameViewData["initial_tags"],
	annotations: AnnotatedMoveDto[],
	tags: GameTagsView,
): Promise<number> {
	return fromResult(
		gen.createGame(dbPath, {
			initialFen,
			initialComment,
			initialTags,
			annotations,
			tags: toTagsDto(tags),
		}),
		{ silent: true },
	);
}

export function selectionStats(
	dbPath: string,
	selector: GameSelector,
): Promise<SelectionStats> {
	return fromResult(gen.selectionStats(dbPath, toSelectorDto(selector)), {
		silent: true,
	});
}

export function cancelIndexRebuild(path: string): Promise<boolean> {
	return fromResult(gen.cancelIndexRebuild(path), { silent: true });
}

export function copyGamesPgn(
	path: string,
	format: string,
	selector: GameSelector,
): Promise<CopyGamesPgnResult> {
	return fromResult(gen.copyGamesPgn(path, format, toSelectorDto(selector)), {
		silent: true,
	});
}

/** Soft-deletes (deleted=true) or restores the selected CBDB games inline. */
export function setGamesDeleted(
	dbPath: string,
	selector: GameSelector,
	deleted: boolean,
): Promise<number> {
	return fromResult(
		gen.setGamesDeleted(dbPath, toSelectorDto(selector), deleted),
		{
			silent: true,
		},
	);
}

/**
 * Whether every game of a database has its opening. False for a cbdb whose
 * games predate opening classification until its `classify-openings` task
 * runs; always true for PGN and ChessBase files.
 */
export function openingsReady(path: string): Promise<boolean> {
	return fromResult(gen.openingsReady(path), { silent: true });
}

// --- Book tab (opening explorer) ---

/** How usable a cbdb's position index is for book queries right now. */
export function bookIndexStatus(path: string): Promise<BookIndexStatus> {
	return fromResult(gen.bookIndexStatus(path), { silent: true });
}

/**
 * Opening-book statistics for one position: per-move game counts, result
 * distribution and rating performance, streamed from the position index.
 * Never triggers an index rebuild; browse stale data when present.
 */
export function bookMoves(
	path: string,
	fen: string,
	limit?: number,
): Promise<BookPositionStats> {
	return fromResult(gen.bookMoves(path, fen, limit ?? null), { silent: true });
}
