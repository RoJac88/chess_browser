import type { DbKind, GameFilter, GameRecord } from "../commands";
import { cbhQueryGames, pgnQueryGames, queryGames } from "../commands";
import type { SortState } from "./composables";
import { hashString } from "./path";

/**
 * Maximum number of games carried in a game-viewer playlist ("Games" tab).
 * The database pane snapshots the current game plus its neighbours in the
 * active filter/sort order when opening a game; the viewer never grows the
 * list beyond this (refresh rebuilds within the same bound).
 */
export const MAX_GAMES = 200;

const PLAYLIST_PREFIX = "chessBrowser.playlist.";
/** Stale playlist payloads left behind by crashed windows are swept on write. */
const PLAYLIST_TTL_MS = 24 * 60 * 60 * 1000;
/** Positional page size used when locating/refreshing playlist windows. */
const PLAYLIST_QUERY_PAGE = 500;

export interface PlaylistPayload {
	version: 1;
	dbPath: string;
	format: DbKind;
	filter: GameFilter;
	sort: SortState;
	currentId: number;
	builtAt: string;
	games: GameRecord[];
}

export interface PlaylistQuery {
	format: DbKind;
	path: string;
	filter: GameFilter;
	sort: SortState;
}

/** Unique storage key for a freshly built playlist (ownership transfers to
 * the game viewer window, which deletes it on close). The process counter
 * disambiguates keys minted within the same millisecond (rapid
 * double-clicks) so two windows never share — and prematurely delete —
 * one payload. */
let playlistKeyCounter = 0;
export function playlistKeyFor(dbPath: string, gameId: number): string {
	playlistKeyCounter += 1;
	return `${PLAYLIST_PREFIX}${hashString(dbPath)}-${gameId}-${Date.now()}-${playlistKeyCounter}`;
}

function isPlaylistPayload(value: unknown): value is PlaylistPayload {
	if (typeof value !== "object" || value === null) return false;
	const v = value as Record<string, unknown>;
	return (
		v.version === 1 &&
		typeof v.dbPath === "string" &&
		typeof v.currentId === "number" &&
		typeof v.builtAt === "string" &&
		Array.isArray(v.games)
	);
}

export function writePlaylist(key: string, payload: PlaylistPayload): void {
	collectStalePlaylists();
	try {
		localStorage.setItem(key, JSON.stringify(payload));
	} catch {
		// Storage full or unavailable: the game still opens, just without
		// a playlist (the Games tab stays hidden).
	}
}

export function readPlaylist(key: string): PlaylistPayload | null {
	try {
		const raw = localStorage.getItem(key);
		if (!raw) return null;
		const parsed: unknown = JSON.parse(raw);
		if (!isPlaylistPayload(parsed)) return null;
		return parsed;
	} catch {
		return null;
	}
}

/** Removes the playlist owned by this window. Best-effort by design: keys
 * are unique per window and stale ones are swept by `writePlaylist`. */
export function removePlaylist(key: string): void {
	try {
		localStorage.removeItem(key);
	} catch {
		// ignore storage failures on teardown
	}
}

function collectStalePlaylists(): void {
	try {
		const now = Date.now();
		const stale: string[] = [];
		for (let i = 0; i < localStorage.length; i++) {
			const key = localStorage.key(i);
			if (!key?.startsWith(PLAYLIST_PREFIX)) continue;
			try {
				const raw = localStorage.getItem(key);
				const parsed: unknown = raw ? JSON.parse(raw) : null;
				if (
					!isPlaylistPayload(parsed) ||
					now - Date.parse(parsed.builtAt) > PLAYLIST_TTL_MS
				) {
					stale.push(key);
				}
			} catch {
				stale.push(key);
			}
		}
		for (const key of stale) localStorage.removeItem(key);
	} catch {
		// never break the open-game path over storage hygiene
	}
}

function queryForFormat(query: PlaylistQuery) {
	if (query.format === "chessbase") return cbhQueryGames;
	if (query.format === "pgn") return pgnQueryGames;
	return queryGames;
}

async function fetchWindow(
	query: PlaylistQuery,
	offset: number,
	limit: number,
	includeTotal: boolean,
): Promise<{ games: GameRecord[]; total: number }> {
	const result = await queryForFormat(query)(
		query.path,
		query.filter,
		offset,
		limit,
		query.sort.column,
		query.sort.direction === "desc",
		includeTotal,
	);
	return { games: result.games, total: result.total };
}

export function playlistIndexOf(games: GameRecord[], gameId: number): number {
	return games.findIndex((g) => g.id === gameId);
}

/**
 * Builds the ordered playlist for `currentIndex` (position of the opened
 * game in the active filter/sort order): the current game plus up to
 * `MAX_GAMES - 1` following games; when the database ends first, earlier
 * games backfill until the bound is met or the beginning is reached.
 * Soft-deleted rows are excluded (they cannot be opened).
 */
export async function buildPlaylist(
	query: PlaylistQuery,
	currentIndex: number,
	currentId: number,
): Promise<PlaylistPayload> {
	const safeIndex = Math.max(0, currentIndex);
	const forward = await fetchWindow(query, safeIndex, MAX_GAMES, true);
	const games = forward.games.filter((g) => !g.deleted);
	if (games.length < MAX_GAMES && safeIndex > 0) {
		const missing = MAX_GAMES - games.length;
		const backfillOffset = Math.max(0, safeIndex - missing);
		const backfill = await fetchWindow(
			query,
			backfillOffset,
			safeIndex - backfillOffset,
			false,
		);
		games.unshift(...backfill.games.filter((g) => !g.deleted));
	}
	return {
		version: 1,
		dbPath: query.path,
		format: query.format,
		filter: query.filter,
		sort: query.sort,
		currentId,
		builtAt: new Date().toISOString(),
		games,
	};
}

/**
 * Locates `gameId` in the active filter/sort order by positional scan.
 * Bounded by the reported total; used by the explicit refresh action.
 */
export async function locateGameIndex(
	query: PlaylistQuery,
	gameId: number,
): Promise<number | null> {
	let offset = 0;
	let total = Number.POSITIVE_INFINITY;
	while (offset < total) {
		const page = await fetchWindow(
			query,
			offset,
			PLAYLIST_QUERY_PAGE,
			offset === 0,
		);
		if (offset === 0) total = page.total;
		const found = page.games.findIndex((g) => g.id === gameId);
		if (found >= 0) return offset + found;
		if (page.games.length === 0) return null;
		offset += page.games.length;
	}
	return null;
}

/**
 * Rebuilds the playlist window around `currentId` with the stored
 * filter/sort snapshot. Explicit user action only (refresh button); when
 * the game no longer matches, the list anchors at the database start.
 */
export async function refreshPlaylist(
	query: PlaylistQuery,
	currentId: number,
): Promise<PlaylistPayload> {
	const index = await locateGameIndex(query, currentId);
	const anchored = index ?? 0;
	return buildPlaylist(query, anchored, currentId);
}
