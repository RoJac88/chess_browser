import type { JSX } from "solid-js";
import { For, Show } from "solid-js";
import type { Crosstable, CrosstableGame } from "../../commands";
import {
	type Colour,
	describeGame,
	formatScore,
	formatTieBreak,
	gamesByRound,
	largestCell,
	NO_ROUND,
	type PlayerGame,
	pointsFor,
	type Selection,
} from "../../lib/crosstable";
import { Button } from "../ui/Button";
import type { CrosstableColumn } from "./CrosstableTable";

export interface CrosstableViewProps {
	table: Crosstable;
	onOpenGame: (gameId: number) => void;
	selection: Selection | null;
	onSelect: (selection: Selection) => void;
	scrollElement: () => HTMLElement | undefined;
}

/** Letters are a little narrower than the digits that widths are given in. */
const LETTER_WIDTH = 0.9;
const MAX_NAME_WIDTH = 28;

/** Four digits, with room for fonts that round some of them up. */
export const ELO_WIDTH = 4.5;

export function textWidth(texts: readonly string[], header: string): number {
	const longest = texts.reduce(
		(most, text) => Math.max(most, text.length),
		header.length,
	);
	return Math.min(Math.ceil(longest * LETTER_WIDTH) + 1, MAX_NAME_WIDTH);
}

/** The players of the game the table was opened from. */
export function seedPlayers(table: Crosstable): ReadonlySet<number> {
	const seed = table.games.find((game) => game.id === table.seedGame);
	return new Set(seed ? [seed.white, seed.black] : []);
}

/** A small square in the colour of the pieces. */
export function ColourMark(props: { colour: Colour }) {
	return (
		<span class={`crosstable__colour crosstable__colour--${props.colour}`} />
	);
}

export function Result(props: {
	view: CrosstableViewProps;
	item: PlayerGame;
	/** Shows which colour the player had. */
	colour?: boolean;
}): JSX.Element {
	const points = () => pointsFor(props.item.game.result, props.item.colour);
	const label = () => describeGame(props.view.table, props.item.game);
	return (
		<Button
			variant="ghost"
			size="sm"
			class="crosstable__result"
			classList={{
				"crosstable__result--win": points() === "1",
				"crosstable__result--loss": points() === "0",
				"crosstable__result--seed":
					props.item.game.id === props.view.table.seedGame,
			}}
			title={label()}
			aria-label={label()}
			onClick={() => props.view.onOpenGame(props.item.game.id)}
		>
			<Show when={props.colour}>
				<ColourMark colour={props.item.colour} />
			</Show>
			{points()}
		</Button>
	);
}

export function playerColumns(
	table: Crosstable,
	options: { team?: boolean } = {},
): CrosstableColumn[] {
	const { players } = table;
	const columns: CrosstableColumn[] = [
		{
			id: "rank",
			header: "#",
			width: Math.max(2, String(players.length).length),
			align: "right",
			render: (_, index) => index + 1,
		},
		{
			id: "player",
			header: "Player",
			width: textWidth(
				players.map((player) => player.name),
				"Player",
			),
			render: (player) => (
				<span title={players[player].name}>
					{players[player].name || "Unknown"}
				</span>
			),
		},
	];
	if (players.some((player) => player.elo !== null)) {
		columns.push({
			id: "elo",
			header: "Elo",
			width: ELO_WIDTH,
			align: "right",
			render: (player) => players[player].elo,
		});
	}
	if (options.team && players.some((player) => player.team !== null)) {
		columns.push({
			id: "team",
			header: "Team",
			width: textWidth(
				players.map((player) => player.team ?? ""),
				"Team",
			),
			render: (player) => (
				<span title={players[player].team ?? undefined}>
					{players[player].team}
				</span>
			),
		});
	}
	return columns;
}

export function scoreColumns(table: Crosstable): CrosstableColumn[] {
	const { players } = table;
	return [
		{
			id: "score",
			header: "Points",
			width: 6,
			align: "right",
			strong: true,
			render: (player) => formatScore(players[player].score),
		},
		{
			id: "games",
			header: "Games",
			width: 6,
			align: "right",
			render: (player) => players[player].games,
		},
	];
}

export function performanceColumns(table: Crosstable): CrosstableColumn[] {
	const { players } = table;
	if (!players.some((player) => player.performance !== null)) return [];
	return [
		{
			id: "performance",
			header: "Perf.",
			title: "Performance rating",
			width: 5,
			align: "right",
			render: (player) => players[player].performance,
		},
	];
}

export function tieBreakColumn(
	table: Crosstable,
	key: "sonnebornBerger" | "buchholz",
): CrosstableColumn {
	return {
		id: key,
		header: key === "buchholz" ? "Buch." : "SB",
		title: key === "buchholz" ? "Buchholz" : "Sonneborn-Berger",
		width: 6,
		align: "right",
		render: (player) => formatTieBreak(table.players[player][key]),
	};
}

/** One column per round: the opponent, the colour and how it ended. */
export function roundColumns(
	view: CrosstableViewProps,
	options: {
		/** Whether their places in the table go before the results. */
		opponents: boolean;
		/** The players in the rows, if not all. */
		players?: readonly number[];
	},
): CrosstableColumn[] {
	const { table } = view;
	const byRound = gamesByRound(table);
	const rounds = [...table.rounds];
	if (table.games.some((game) => game.round === null)) {
		rounds.push(NO_ROUND);
	}
	const rankWidth = options.opponents ? String(table.players.length).length : 0;
	const cells = options.players?.map((player) => byRound[player]) ?? byRound;
	const width = rankWidth + 1 + largestCell(cells) * 3;
	return rounds.map((round) => ({
		id: `round-${round}`,
		header: round === NO_ROUND ? "?" : String(round),
		title: round === NO_ROUND ? "Round unknown" : `Round ${round}`,
		width,
		align: "center",
		render: (player) => {
			const games = byRound[player].get(round) ?? [];
			return (
				<For each={games}>
					{(item, index) => (
						<>
							<Show
								when={
									options.opponents &&
									games[index() - 1]?.opponent !== item.opponent
								}
							>
								<span
									class="crosstable__opponent"
									title={table.players[item.opponent].name}
								>
									{item.opponent + 1}
								</span>
							</Show>
							<Result view={view} item={item} colour />
						</>
					)}
				</For>
			);
		},
	}));
}

/** One column per game of two players. */
export function gameColumns(
	view: CrosstableViewProps,
	games: readonly CrosstableGame[],
): CrosstableColumn[] {
	return games.map((game, index) => ({
		id: `game-${game.id}`,
		header: String(index + 1),
		width: 3,
		align: "center",
		render: (player) => (
			<Result
				view={view}
				item={
					player === game.white
						? { game, opponent: game.black, colour: "white" }
						: { game, opponent: game.white, colour: "black" }
				}
				colour
			/>
		),
	}));
}
