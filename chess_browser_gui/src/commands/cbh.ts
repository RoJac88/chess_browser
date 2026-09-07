import { commands as gen } from "../bindings";
import { fromResult } from "./error";
import { toGamesQuery } from "./mappings";
import type {
	EntityEntry,
	GameFilter,
	GameRecord,
	GamesPage,
	GameViewData,
} from "./types";

// --- ChessBase (classic CBH, read-only) ---

export function cbhQueryGames(
	path: string,
	filter: GameFilter,
	offset: number,
	limit: number,
	sortColumn: keyof GameRecord,
	descending: boolean,
	includeTotal = true,
): Promise<GamesPage> {
	return fromResult(
		gen.cbhQueryGames(
			path,
			toGamesQuery(filter, offset, limit, sortColumn, descending, includeTotal),
		),
		{ silent: true },
	);
}

export function cbhLoadGame(
	path: string,
	gameId: number,
): Promise<GameViewData> {
	return fromResult(gen.cbhLoadGame(path, gameId), { silent: true });
}

export function cbhListPlayers(path: string): Promise<EntityEntry[]> {
	return fromResult(gen.cbhListPlayers(path), { silent: true });
}

export function cbhListEvents(path: string): Promise<EntityEntry[]> {
	return fromResult(gen.cbhListEvents(path), { silent: true });
}
