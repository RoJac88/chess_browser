import { beforeEach, describe, expect, it, vi } from "vitest";
import type { GameRecord } from "../commands";

const { fakeDb, queryImpl } = vi.hoisted(() => {
	const fakeDb: GameRecord[] = [];
	const queryImpl = vi.fn(
		(
			_path: string,
			_filter: unknown,
			offset: number,
			limit: number,
			_sortColumn: unknown,
			_descending: boolean,
			includeTotal: boolean,
		) => ({
			total: includeTotal ? fakeDb.length : 0,
			offset,
			games: fakeDb.slice(offset, offset + limit),
		}),
	);
	return { fakeDb, queryImpl };
});

vi.mock("../commands", () => ({
	queryGames: queryImpl,
	pgnQueryGames: queryImpl,
	cbhQueryGames: queryImpl,
}));

import {
	buildPlaylist,
	locateGameIndex,
	MAX_GAMES,
	type PlaylistPayload,
	type PlaylistQuery,
	playlistIndexOf,
	playlistKeyFor,
	readPlaylist,
	refreshPlaylist,
	removePlaylist,
	writePlaylist,
} from "./playlist";

function makeGame(id: number, deleted = false): GameRecord {
	return {
		id,
		white: `White ${id}`,
		black: `Black ${id}`,
		white_elo: null,
		black_elo: null,
		event: "Test",
		site: "",
		date: "",
		date_year: null,
		date_month: null,
		date_day: null,
		round: "",
		result: "*",
		moves: 40,
		deleted,
		eco: "",
		opening: "",
	};
}

const query: PlaylistQuery = {
	format: "chess_browser",
	path: "/db/test.cbdb",
	filter: {},
	sort: { column: "id", direction: "asc" },
};

function seedDb(count: number, deletedIds: number[] = []) {
	fakeDb.length = 0;
	for (let id = 1; id <= count; id++) {
		fakeDb.push(makeGame(id, deletedIds.includes(id)));
	}
}

function fakeStorage() {
	const store = new Map<string, string>();
	return {
		getItem: (k: string) => store.get(k) ?? null,
		setItem: (k: string, v: string) => void store.set(k, v),
		removeItem: (k: string) => void store.delete(k),
		key: (i: number) => [...store.keys()][i] ?? null,
		get length() {
			return store.size;
		},
	};
}

describe("buildPlaylist", () => {
	beforeEach(() => {
		queryImpl.mockClear();
	});

	it("takes the current game plus following games up to MAX_GAMES", async () => {
		seedDb(500);
		const payload = await buildPlaylist(query, 100, 101);
		expect(payload.games.length).toBe(MAX_GAMES);
		expect(payload.games[0].id).toBe(101);
		expect(payload.games[MAX_GAMES - 1].id).toBe(300);
		expect(payload.currentId).toBe(101);
	});

	it("backfills earlier games when the database ends first", async () => {
		seedDb(500);
		const payload = await buildPlaylist(query, 490, 491);
		expect(payload.games.length).toBe(MAX_GAMES);
		expect(payload.games[0].id).toBe(301);
		expect(payload.games[payload.games.length - 1].id).toBe(500);
	});

	it("stops at the beginning of small databases", async () => {
		seedDb(30);
		const payload = await buildPlaylist(query, 25, 26);
		expect(payload.games.length).toBe(30);
		expect(payload.games[0].id).toBe(1);
		expect(payload.games[29].id).toBe(30);
	});

	it("excludes soft-deleted games", async () => {
		seedDb(500, [101, 102, 495]);
		const payload = await buildPlaylist(query, 100, 103);
		// Forward shrank below the bound through filtering, so the window
		// backfills predecessors to stay at MAX_GAMES.
		expect(payload.games.length).toBe(MAX_GAMES);
		expect(payload.games.some((g) => g.deleted)).toBe(false);
		expect(payload.games[0].id).toBe(99);
		expect(playlistIndexOf(payload.games, 103)).toBeGreaterThanOrEqual(0);
	});
});

describe("locateGameIndex / refreshPlaylist", () => {
	beforeEach(() => {
		queryImpl.mockClear();
	});

	it("locates a game by positional scan", async () => {
		seedDb(1200);
		await expect(locateGameIndex(query, 750)).resolves.toBe(749);
		await expect(locateGameIndex(query, 99999)).resolves.toBeNull();
	});

	it("rebuilds the window around the current game", async () => {
		seedDb(500);
		const payload = await refreshPlaylist(query, 250);
		expect(payload.games.length).toBe(MAX_GAMES);
		expect(playlistIndexOf(payload.games, 250)).toBeGreaterThanOrEqual(0);
		expect(payload.currentId).toBe(250);
	});
});

describe("playlist storage", () => {
	beforeEach(() => {
		vi.stubGlobal("localStorage", fakeStorage());
	});

	it("round-trips payloads under unique keys and removes on demand", () => {
		const keyA = playlistKeyFor("/db/a.cbdb", 1);
		const keyB = playlistKeyFor("/db/a.cbdb", 1);
		expect(keyA).not.toBe(keyB);
		const payload: PlaylistPayload = {
			version: 1,
			dbPath: "/db/a.cbdb",
			format: "chess_browser",
			filter: {},
			sort: { column: "id", direction: "asc" },
			currentId: 1,
			builtAt: new Date().toISOString(),
			games: [makeGame(1), makeGame(2)],
		};
		writePlaylist(keyA, payload);
		expect(readPlaylist(keyA)).toEqual(payload);
		expect(readPlaylist(keyB)).toBeNull();
		removePlaylist(keyA);
		expect(readPlaylist(keyA)).toBeNull();
	});

	it("sweeps stale payloads on write", () => {
		const stale: PlaylistPayload = {
			version: 1,
			dbPath: "/db/old.cbdb",
			format: "chess_browser",
			filter: {},
			sort: { column: "id", direction: "asc" },
			currentId: 1,
			builtAt: new Date(Date.now() - 25 * 60 * 60 * 1000).toISOString(),
			games: [makeGame(1)],
		};
		const staleKey = playlistKeyFor("/db/old.cbdb", 1);
		writePlaylist(staleKey, stale);
		expect(readPlaylist(staleKey)).not.toBeNull();
		writePlaylist(playlistKeyFor("/db/new.cbdb", 9), {
			...stale,
			dbPath: "/db/new.cbdb",
			builtAt: new Date().toISOString(),
		});
		expect(readPlaylist(staleKey)).toBeNull();
	});
});
