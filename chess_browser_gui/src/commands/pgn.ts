import { commands as gen } from "../bindings";
import { fromResult } from "./error";
import { toGamesQuery, toSelectorDto, toTagsDto } from "./mappings";
import type {
	AnnotatedMoveDto,
	GameFilter,
	GameRecord,
	GameSelector,
	GamesPage,
	GameTagsView,
	GameViewData,
	PgnParseError,
} from "./types";

export function pgnDeleteGames(
	dbPath: string,
	indices: number[],
): Promise<number> {
	return fromResult(gen.pgnDeleteGames(dbPath, indices), { silent: true });
}

/**
 * Server-side sorted, filtered, paged listing for PGN files. Mirrors
 * `queryGames`; the backend evaluates filters over the in-memory catalog.
 */
export function pgnQueryGames(
	path: string,
	filter: GameFilter,
	offset: number,
	limit: number,
	sortColumn: keyof GameRecord,
	descending: boolean,
	includeTotal = true,
): Promise<GamesPage> {
	return fromResult(
		gen.pgnQueryGames(
			path,
			toGamesQuery(filter, offset, limit, sortColumn, descending, includeTotal),
		),
		{ silent: true },
	);
}

/** Sections of a PGN file that failed to parse (lazy status-banner data). */
export function pgnParseErrors(path: string): Promise<PgnParseError[]> {
	return fromResult(gen.pgnParseErrors(path), { silent: true });
}

/** Resolves an ids/all-matching selection into PGN file ordinals. */
export function pgnMatchingIds(
	path: string,
	selector: GameSelector,
): Promise<number[]> {
	return fromResult(gen.pgnMatchingIds(path, toSelectorDto(selector)), {
		silent: true,
	});
}

export function pgnLoadGame(
	dbPath: string,
	gameId: number,
): Promise<GameViewData> {
	return fromResult(gen.pgnLoadGame(dbPath, gameId), { silent: true });
}

export function pgnSaveGame(
	dbPath: string,
	gameId: number,
	initialFen: string,
	initialComment: string | null,
	initialTags: GameViewData["initial_tags"],
	annotations: AnnotatedMoveDto[],
	tags: GameTagsView,
): Promise<void> {
	return fromResult(
		gen.pgnSaveGame(dbPath, {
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

export function pgnCreateGame(
	dbPath: string,
	initialFen: string,
	initialComment: string | null,
	initialTags: GameViewData["initial_tags"],
	annotations: AnnotatedMoveDto[],
	tags: GameTagsView,
): Promise<number> {
	return fromResult(
		gen.pgnCreateGame(dbPath, {
			initialFen,
			initialComment,
			initialTags,
			annotations,
			tags: toTagsDto(tags),
		}),
		{ silent: true },
	);
}
