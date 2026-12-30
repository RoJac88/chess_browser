import { describe, expect, it } from "vitest";
import type {
	Crosstable,
	CrosstableGame,
	KnockoutTie,
	TeamTable,
} from "../commands";
import {
	describeBasis,
	describeGame,
	encounterOf,
	formatDates,
	formatLabel,
	formatPoints,
	formatScore,
	formatTieBreak,
	gamesByOpponent,
	gamesByRound,
	isLargeBracket,
	largestCell,
	layoutBracket,
	matchesBy,
	NO_ROUND,
	openingStage,
	pointsFor,
	sideName,
	teamBoards,
	viewLabel,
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
		teamTable: null,
		knockout: null,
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

const tie = (
	sides: [number, number],
	stage: number,
	next: number | null,
	extra: Partial<KnockoutTie> = {},
): KnockoutTie => ({
	encounter: { sides, points: [2, 0], games: [] },
	stage,
	decided: true,
	secondary: false,
	thirdPlace: false,
	next,
	...extra,
});

describe("brackets", () => {
	it("puts each tie between those that led to it", () => {
		const { middle, rows } = layoutBracket([
			tie([1, 2], 0, 1),
			tie([0, 1], 1, null),
			tie([0, 3], 0, 1),
		]);
		// The winner of the final came from the last tie, which goes on top.
		expect(middle).toEqual([1.5, 1, 0.5]);
		expect(rows).toBe(2);
	});

	it("keeps a bye level and loose ends below", () => {
		const { middle, rows } = layoutBracket([
			tie([0, 5], 0, 2),
			tie([3, 4], 0, null),
			tie([0, 1], 1, null),
		]);
		expect(middle).toEqual([0.5, 1.5, 0.5]);
		expect(rows).toBe(2);
	});

	it("lists matches between losers below their stage", () => {
		const { middle, rows } = layoutBracket([
			tie([0, 3], 0, 2),
			tie([1, 2], 0, 2),
			tie([0, 1], 1, null),
			tie([2, 3], 1, null, { secondary: true, thirdPlace: true }),
		]);
		expect(middle[2]).toBe(1);
		// Clear of the final, with room for the heading.
		expect(middle[3]).toBeGreaterThan(2);
		expect(rows).toBeGreaterThanOrEqual(middle[3] + 0.5);
	});
});

describe("large brackets", () => {
	// 32 players: stages of 16, 8, 4, 2 and 1 ties.
	const ties = [16, 8, 4, 2, 1].flatMap((count, stage) =>
		Array.from({ length: count }, () => tie([0, 1], stage, null)),
	);

	it("open late enough to be surveyed", () => {
		expect(openingStage(ties, 4)).toBe(1);
		expect(openingStage(ties, 2)).toBe(1);
		expect(openingStage(ties, 0)).toBe(0);
		expect(isLargeBracket(ties)).toBe(true);
		const late = ties.slice(16).map((item) => ({
			...item,
			stage: item.stage - 1,
		}));
		expect(isLargeBracket(late)).toBe(false);
	});

	it("open whole when many winners qualify", () => {
		expect(openingStage(ties.slice(0, 16), 0)).toBe(0);
		const qualifiers = [20, 10].flatMap((count, stage) =>
			Array.from({ length: count }, () => tie([0, 1], stage, null)),
		);
		expect(openingStage(qualifiers, 1)).toBe(0);
	});

	it("are laid out from the stage they start at", () => {
		const halves = [tie([0, 3], 0, 2), tie([1, 2], 0, 2), tie([0, 1], 1, null)];
		expect(layoutBracket(halves).rows).toBe(2);
		expect(layoutBracket(halves, 1)).toEqual({ middle: [0, 0, 0.5], rows: 1 });
	});
});

describe("teams", () => {
	/** Two boards in each of two rounds; B plays both matches. */
	const table: Crosstable = {
		...tableOf(
			[
				game(1, 0, 2, "1-0", 1),
				game(2, 3, 1, "1/2-1/2", 1),
				game(3, 2, 4, "0-1", 2),
				game(4, 5, 3, "1-0", 2),
			],
			["A1", "A2", "B1", "B2", "C1", "C2"],
		),
		format: "team",
	};
	const teamOf = (name: string, players: number[]) => ({
		name,
		wins: 0,
		draws: 0,
		losses: 0,
		matchPoints: 0,
		boardPoints: 0,
		sonnebornBerger: 0,
		players,
	});
	const teams: TeamTable = {
		format: "swiss",
		teams: [teamOf("A", [0, 1]), teamOf("B", [2, 3]), teamOf("C", [4, 5])],
		matches: [
			{
				encounter: { sides: [0, 1], points: [1.5, 0.5], games: [0, 1] },
				round: 1,
			},
			{ encounter: { sides: [1, 2], points: [0, 2], games: [2, 3] }, round: 2 },
		],
		rounds: [1, 2],
		sections: [],
	};
	const event: Crosstable = { ...table, teamTable: teams };

	it("names what is on show", () => {
		expect(formatLabel(table)).toBe("Team event");
		expect(formatLabel(event)).toBe("Team Swiss");
		expect(viewLabel(table, "scores")).toBe("Scores");
		expect(viewLabel(event, "scores")).toBe("Players");
		expect(sideName(table, 1)).toBe("A2");
		expect(sideName(event, 1)).toBe("B");
		expect(formatPoints([3.5, 0.5])).toBe("3½–½");
	});

	it("lists matches by round and by opponent", () => {
		const byRound = matchesBy(teams, "round");
		expect(
			byRound[1].get(2)?.map(({ opponent, side }) => [opponent, side]),
		).toEqual([[2, 0]]);
		expect(byRound[0].has(2)).toBe(false);
		expect(matchesBy(teams, "opponent")[1].get(0)?.[0].side).toBe(1);
	});

	it("shows boards from the first team's side", () => {
		const boards = teamBoards(event, teams, teams.matches[0].encounter);
		expect(boards.map(({ colour, players }) => [colour, players])).toEqual([
			["white", [0, 2]],
			["black", [1, 3]],
		]);
	});

	it("finds the match or tie of a game", () => {
		expect(encounterOf(event, "teamRounds", 4)?.title).toBe("Round 2");
		expect(encounterOf(event, "teamRounds", 9)).toBeNull();
		expect(encounterOf(table, "scores", 4)).toBeNull();
		const both = tie([2, 0], 0, null, {
			encounter: { sides: [2, 0], points: [2, 0], games: [2, 3] },
		});
		const knockout = { stages: ["Final"], ties: [both] };
		expect(encounterOf({ ...event, knockout }, "knockout", 4)?.title).toBe(
			"Final",
		);
		expect(encounterOf({ ...event, knockout }, "teamRounds", 4)?.title).toBe(
			"Round 2",
		);
		const third = { ...knockout, ties: [{ ...both, thirdPlace: true }] };
		expect(
			encounterOf({ ...table, knockout: third }, "knockout", 3)?.title,
		).toBe("Third place");
	});
});
