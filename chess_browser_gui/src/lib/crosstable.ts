import type {
	Crosstable,
	CrosstableGame,
	CrosstableView,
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

export const FORMAT_LABELS: Record<TournamentFormat, string> = {
	match: "Match",
	roundRobin: "Round robin",
	groups: "Round robin groups",
	scheveningen: "Scheveningen",
	swiss: "Swiss",
	knockout: "Knockout",
	team: "Team event",
	unknown: "Unknown format",
};

export const VIEW_LABELS: Record<CrosstableView, string> = {
	grid: "Grid",
	swiss: "Rounds",
	match: "Match",
	scores: "Scores",
};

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
export function largestCell(cells: Map<number, PlayerGame[]>[]): number {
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
