import { describe, expect, it } from "vitest";
import type { Crosstable, CrosstableGame } from "../commands";
import {
	describeBasis,
	describeGame,
	formatDates,
	formatScore,
	formatTieBreak,
	gamesByOpponent,
	gamesByRound,
	largestCell,
	NO_ROUND,
	pointsFor,
} from "./crosstable";

const game = (
	id: number,
	white: number,
	black: number,
	result: string,
	round: number | null = null,
): CrosstableGame => ({ id, white, black, result, round });

function tableOf(games: CrosstableGame[], names: string[]): Crosstable {
	return {
		event: "Test",
		site: "",
		dateFrom: null,
		dateTo: null,
		format: "unknown",
		defaultView: "scores",
		views: ["scores"],
		players: names.map((name) => ({
			name,
			elo: null,
			team: null,
			games: 0,
			wins: 0,
			draws: 0,
			losses: 0,
			score: 0,
			performance: null,
			sonnebornBerger: 0,
			buchholz: 0,
		})),
		games,
		rounds: [],
		sections: [],
		seedGame: games[0]?.id ?? 0,
		duplicates: 0,
		unnamedEvent: false,
		teamsMissing: false,
	};
}

describe("numbers", () => {
	it("writes half points as a fraction", () => {
		expect([0, 0.5, 1, 7.5, 10].map(formatScore)).toEqual([
			"0",
			"½",
			"1",
			"7½",
			"10",
		]);
	});

	it("keeps the quarters of tie-breaks", () => {
		expect([62.75, 57.5, 21, 0.1 + 0.2].map(formatTieBreak)).toEqual([
			"62.75",
			"57.5",
			"21",
			"0.3",
		]);
	});

	it("reads results from either side", () => {
		const both = (result: string) => [
			pointsFor(result, "white"),
			pointsFor(result, "black"),
		];
		expect(both("1-0")).toEqual(["1", "0"]);
		expect(both("0-1")).toEqual(["0", "1"]);
		expect(both("1/2-1/2")).toEqual(["½", "½"]);
		expect(both("*")).toEqual(["*", "*"]);
	});
});

describe("cells", () => {
	const table = tableOf(
		[game(1, 0, 1, "1-0", 1), game(2, 1, 0, "1/2-1/2", 1), game(3, 0, 2, "*")],
		["A", "B", "C"],
	);

	it("groups each player's games by opponent", () => {
		const cells = gamesByOpponent(table);
		expect(cells[0].get(1)?.map((item) => item.colour)).toEqual([
			"white",
			"black",
		]);
		expect(cells[2].get(0)?.map((item) => item.game.id)).toEqual([3]);
		expect(cells[2].has(1)).toBe(false);
		expect(largestCell(cells)).toBe(2);
	});

	it("groups by round and keeps games without one", () => {
		const cells = gamesByRound(table);
		expect(cells[1].get(1)).toHaveLength(2);
		expect(cells[0].get(NO_ROUND)?.[0].opponent).toBe(2);
	});

	it("says at least one game fits a cell", () => {
		expect(largestCell(gamesByRound(tableOf([], [])))).toBe(1);
	});
});

describe("texts", () => {
	it("describes a game", () => {
		const table = tableOf(
			[game(1, 0, 1, "0-1", 4), game(2, 1, 0, "*")],
			["Anand", "Topalov"],
		);
		expect(table.games.map((item) => describeGame(table, item))).toEqual([
			"Round 4: Anand 0–1 Topalov",
			"Topalov – Anand",
		]);
	});

	it("shows only what is known of the dates", () => {
		expect(formatDates("2013.03.15", "2013.04.01")).toBe(
			"2013.03.15 – 2013.04.01",
		);
		expect(formatDates("2025.01.21", "2025.01.21")).toBe("2025.01.21");
		expect(formatDates("1977.??.??", "1977.??.??")).toBe("1977");
		expect(formatDates("2001.??.??", "2001.07.21")).toBe("2001");
		expect(formatDates("2001.07.??", "2002.01.??")).toBe("2001.07 – 2002.01");
		expect(formatDates(null, null)).toBe("");
	});

	it("mentions copies only when there were some", () => {
		const table = tableOf([game(1, 0, 1, "1-0")], ["A", "B"]);
		expect(describeBasis(table)).toBe(
			"Based on 1 game in this database. Byes, forfeits and missing games are not counted.",
		);
		expect(describeBasis({ ...table, duplicates: 55 })).toContain(
			"(55 duplicates left out)",
		);
	});
});
