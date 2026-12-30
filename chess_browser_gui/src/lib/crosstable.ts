import type {
	Crosstable,
	CrosstableGame,
	CrosstableView,
	Encounter,
	KnockoutTie,
	TeamTable,
	TournamentFormat,
} from "../commands";
import { pluralize } from "./format";

export type Colour = "white" | "black";

/** A game as one of its players sees it. */
export interface PlayerGame {
	game: CrosstableGame;
	/** Index of the opponent in the table's players. */
	opponent: number;
	colour: Colour;
}

const FORMAT_LABELS: Record<TournamentFormat, string> = {
	match: "Match",
	roundRobin: "Round robin",
	groups: "Round robin groups",
	scheveningen: "Scheveningen",
	swiss: "Swiss",
	knockout: "Knockout",
	team: "Team event",
	unknown: "Unknown format",
};

const TEAM_FORMAT_LABELS: Partial<Record<TournamentFormat, string>> = {
	match: "Team match",
	roundRobin: "Team round robin",
	groups: "Team groups",
	swiss: "Team Swiss",
	knockout: "Team knockout",
};

export function formatLabel(table: Crosstable): string {
	const teams = table.teamTable;
	return (
		(teams && TEAM_FORMAT_LABELS[teams.format]) ?? FORMAT_LABELS[table.format]
	);
}

const VIEW_LABELS: Record<CrosstableView, string> = {
	grid: "Grid",
	swiss: "Rounds",
	match: "Match",
	knockout: "Bracket",
	teamGrid: "Grid",
	teamRounds: "Rounds",
	scores: "Scores",
};

export function viewLabel(table: Crosstable, view: CrosstableView): string {
	// Next to views of the teams, "Scores" would not say whose.
	return view === "scores" && table.teamTable ? "Players" : VIEW_LABELS[view];
}

/** `7.5` as `7½`, `0.5` as `½`. */
export function formatScore(score: number): string {
	const whole = Math.floor(score);
	if (whole === score) return String(whole);
	return whole === 0 ? "½" : `${whole}½`;
}

/** Tie-break sums also have quarters: `62.75`, `57.5`, `21`. */
export function formatTieBreak(value: number): string {
	return String(Math.round(value * 100) / 100);
}

/** One player's side of a PGN result: `1`, `½`, `0`, or `*` when the game
 * has no result. */
export function pointsFor(result: string, colour: Colour): string {
	if (result === "1/2-1/2") return "½";
	if (result === "1-0") return colour === "white" ? "1" : "0";
	if (result === "0-1") return colour === "black" ? "1" : "0";
	return "*";
}

function collect(
	table: Crosstable,
	keyOf: (game: CrosstableGame, opponent: number) => number | null,
): Map<number, PlayerGame[]>[] {
	const cells = table.players.map(() => new Map<number, PlayerGame[]>());
	for (const game of table.games) {
		for (const [player, opponent, colour] of [
			[game.white, game.black, "white"],
			[game.black, game.white, "black"],
		] as const) {
			const key = keyOf(game, opponent);
			if (key === null) continue;
			const list = cells[player].get(key);
			if (list) list.push({ game, opponent, colour });
			else cells[player].set(key, [{ game, opponent, colour }]);
		}
	}
	return cells;
}

/** For each player, the games by opponent. */
export function gamesByOpponent(table: Crosstable) {
	return collect(table, (_, opponent) => opponent);
}

/** The round that stands for games without a round number. */
export const NO_ROUND = 0;

/** For each player, the games by round. */
export function gamesByRound(table: Crosstable) {
	return collect(table, (game) => game.round ?? NO_ROUND);
}

/** The most games any single cell holds, at least 1. */
export function largestCell(cells: Map<number, unknown[]>[]): number {
	let most = 1;
	for (const row of cells) {
		for (const games of row.values()) most = Math.max(most, games.length);
	}
	return most;
}

/** `Round 4: Aronian, Levon ½–½ Topalov, Veselin` */
export function describeGame(table: Crosstable, game: CrosstableGame): string {
	const white = pointsFor(game.result, "white");
	const black = pointsFor(game.result, "black");
	const score = white === "*" ? "–" : `${white}–${black}`;
	const players = `${table.players[game.white].name} ${score} ${table.players[game.black].name}`;
	return game.round === null ? players : `Round ${game.round}: ${players}`;
}

/** What the panel below the table shows: the match or tie that a game
 * belongs to, or a team by its name. Both survive a reload of the table. */
export type Selection =
	| { kind: "encounter"; gameId: number }
	| { kind: "team"; name: string };

/** The names of the sides that encounters refer to. */
export function sideName(table: Crosstable, side: number): string {
	return (table.teamTable?.teams ?? table.players)[side]?.name || "Unknown";
}

/** `3½–2½` */
export function formatPoints([a, b]: readonly [number, number]): string {
	return `${formatScore(a)}–${formatScore(b)}`;
}

/** The match or tie a game belongs to, with its stage or round. In a team
 * knockout that is the tie in the bracket and the match elsewhere. */
export function encounterOf(
	table: Crosstable,
	view: CrosstableView,
	gameId: number,
): { title: string; encounter: Encounter } | null {
	const index = table.games.findIndex((game) => game.id === gameId);
	const has = (item: { encounter: Encounter }) =>
		item.encounter.games.includes(index);
	const { knockout, teamTable } = table;
	if (knockout && (view === "knockout" || !teamTable)) {
		const tie = knockout.ties.find(has);
		return tie
			? {
					title: tie.thirdPlace ? "Third place" : knockout.stages[tie.stage],
					encounter: tie.encounter,
				}
			: null;
	}
	const match = teamTable?.matches.find(has);
	return match
		? { title: `Round ${match.round}`, encounter: match.encounter }
		: null;
}

/** A board of a team match, seen from the first team. */
export interface TeamBoard {
	game: CrosstableGame;
	/** The colour of the first team's player. */
	colour: Colour;
	/** Indexes of the players, the first team's before the other's. */
	players: [number, number];
}

export function teamBoards(
	table: Crosstable,
	teams: TeamTable,
	encounter: Encounter,
): TeamBoard[] {
	const [first, second] = encounter.sides.map(
		(side) => new Set(teams.teams[side].players),
	);
	return encounter.games.map((index) => {
		const game = table.games[index];
		const { white, black } = game;
		return first.has(white) && second.has(black)
			? { game, colour: "white", players: [white, black] }
			: { game, colour: "black", players: [black, white] };
	});
}

/** One team's side of a match. */
export interface TeamResult {
	encounter: Encounter;
	opponent: number;
	/** Which of the encounter's sides the team is. */
	side: 0 | 1;
}

/** For each team, its matches by opponent or by round. */
export function matchesBy(
	teams: TeamTable,
	key: "opponent" | "round",
): Map<number, TeamResult[]>[] {
	const cells = teams.teams.map(() => new Map<number, TeamResult[]>());
	for (const { encounter, round } of teams.matches) {
		for (const side of [0, 1] as const) {
			const opponent = encounter.sides[1 - side];
			const at = key === "round" ? round : opponent;
			const row = cells[encounter.sides[side]];
			const result = { encounter, opponent, side };
			const list = row.get(at);
			if (list) list.push(result);
			else row.set(at, [result]);
		}
	}
	return cells;
}

export interface BracketLayout {
	/** The height of each tie's middle, in rows from the top. */
	middle: number[];
	rows: number;
}

/** The space above matches between losers, in rows, for their heading. */
const HEADING_ROWS = 0.4;

/** Places the ties of a bracket from one stage on: each halfway between the
 * two that led to it, and the matches between losers below the rest of
 * their stage. Ties of earlier stages stay at 0. */
export function layoutBracket(
	ties: readonly KnockoutTie[],
	fromStage = 0,
): BracketLayout {
	const feeders = ties.map((): number[] => []);
	const shown = (tie: KnockoutTie) => tie.stage >= fromStage;
	ties.forEach((tie, index) => {
		if (tie.next !== null && shown(tie)) feeders[tie.next].push(index);
	});
	const middle = ties.map(() => 0);
	let rows = 0;
	const place = (index: number) => {
		const { sides } = ties[index].encounter;
		// The path of the side listed first comes in from above.
		const from = [...feeders[index]].sort(
			(a, b) =>
				sides.indexOf(ties[a].encounter.sides[0]) -
				sides.indexOf(ties[b].encounter.sides[0]),
		);
		from.forEach(place);
		middle[index] =
			from.length > 0
				? from.reduce((sum, tie) => sum + middle[tie], 0) / from.length
				: rows++ + 0.5;
	};
	// From the final back, so that loose ends come below the main bracket.
	for (let index = ties.length - 1; index >= 0; index--) {
		const { next, secondary } = ties[index];
		if (next === null && !secondary && shown(ties[index])) place(index);
	}
	const below = new Map<number, number>();
	ties.forEach((tie, index) => {
		if (!tie.secondary) {
			const lowest = below.get(tie.stage) ?? 0;
			below.set(tie.stage, Math.max(lowest, middle[index] + 0.5));
		}
	});
	const headed = new Set<number>();
	ties.forEach((tie, index) => {
		if (!tie.secondary || !shown(tie)) return;
		const heading = headed.has(tie.stage) ? 0 : HEADING_ROWS;
		headed.add(tie.stage);
		const top = (below.get(tie.stage) ?? 0) + heading;
		middle[index] = top + 0.5;
		below.set(tie.stage, top + 1);
		rows = Math.max(rows, top + 1);
	});
	return { middle, rows };
}

/** Ties in a stage that still fit a window reasonably well. */
const FEW_TIES = 8;

function tiesByStage(ties: readonly KnockoutTie[]): number[] {
	const counts: number[] = [];
	for (const { stage, secondary } of ties) {
		counts[stage] = (counts[stage] ?? 0) + (secondary ? 0 : 1);
	}
	return counts;
}

/** Whether a bracket is worth looking at from a later stage on. */
export function isLargeBracket(ties: readonly KnockoutTie[]): boolean {
	return tiesByStage(ties).some((count) => count > FEW_TIES);
}

/** The stage a bracket opens at: the first with few ties, or the given one
 * where that is earlier. */
export function openingStage(
	ties: readonly KnockoutTie[],
	stageInView: number,
): number {
	const counts = tiesByStage(ties);
	// Many separate brackets have no late stages to look at.
	if (counts[counts.length - 1] > FEW_TIES) return 0;
	let stage = stageInView;
	while (stage > 0 && counts[stage - 1] <= FEW_TIES) stage--;
	return stage;
}

/** Drops the unknown parts of a PGN date: `1977.??.??` is `1977`. */
function knownDate(date: string): string {
	return date.replace(/(\.\?+)+$/, "");
}

/** The time a tournament took: `2013.03.15 – 2013.04.01`, or one date. */
export function formatDates(from: string | null, to: string | null): string {
	const start = from ? knownDate(from) : "";
	const end = to ? knownDate(to) : "";
	// Mixed precision, as in 2001 and 2001.07.21: the day says nothing about
	// how long it took.
	if (!start || end.startsWith(start)) return start;
	if (!end || start.startsWith(end)) return end;
	return `${start} – ${end}`;
}

/** Tells what the numbers rest on, since databases are rarely complete. */
export function describeBasis(table: Crosstable): string {
	const games = table.games.length;
	const copies = table.duplicates;
	const left =
		copies > 0
			? ` (${copies.toLocaleString()} ${pluralize(copies, "duplicate")} left out)`
			: "";
	return `Based on ${games.toLocaleString()} ${pluralize(games, "game")} in this database${left}. Byes, forfeits and missing games are not counted.`;
}
