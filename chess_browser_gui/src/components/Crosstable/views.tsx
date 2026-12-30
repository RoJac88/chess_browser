import type { JSX } from "solid-js";
import { For, Show } from "solid-js";
import type { Crosstable, GridSection } from "../../commands";
import {
	describeGame,
	formatScore,
	formatTieBreak,
	gamesByOpponent,
	gamesByRound,
	largestCell,
	NO_ROUND,
	type PlayerGame,
	pointsFor,
} from "../../lib/crosstable";
import { Button } from "../ui/Button";
import { type CrosstableColumn, CrosstableTable } from "./CrosstableTable";

export interface CrosstableViewProps {
	table: Crosstable;
	onOpenGame: (gameId: number) => void;
	scrollElement: () => HTMLElement | undefined;
}

/** Letters are a little narrower than the digits that widths are given in. */
const LETTER_WIDTH = 0.9;
const MAX_NAME_WIDTH = 28;

function textWidth(texts: readonly string[], header: string): number {
	const longest = texts.reduce(
		(most, text) => Math.max(most, text.length),
		header.length,
	);
	return Math.min(Math.ceil(longest * LETTER_WIDTH) + 1, MAX_NAME_WIDTH);
}

/** The players of the game the table was opened from. */
function seedPlayers(table: Crosstable): ReadonlySet<number> {
	const seed = table.games.find((game) => game.id === table.seedGame);
	return new Set(seed ? [seed.white, seed.black] : []);
}

function Result(props: {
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
				<span
					class={`crosstable__colour crosstable__colour--${props.item.colour}`}
				/>
			</Show>
			{points()}
		</Button>
	);
}

function playerColumns(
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
			width: 4,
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

function scoreColumns(table: Crosstable): CrosstableColumn[] {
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

function performanceColumns(table: Crosstable): CrosstableColumn[] {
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

function tieBreakColumn(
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

/** Players against players. */
export function GridView(props: CrosstableViewProps) {
	const cells = () => gamesByOpponent(props.table);

	const columns = (section: GridSection): CrosstableColumn[] => {
		const byOpponent = cells();
		const width = Math.max(2, largestCell(byOpponent) * 1.6);
		return [
			...playerColumns(props.table),
			...section.columns.map(
				(opponent, index): CrosstableColumn => ({
					id: `opponent-${opponent}`,
					header: String(index + 1),
					title: props.table.players[opponent].name,
					width,
					align: "center",
					render: (player) =>
						player === opponent ? (
							<span class="crosstable__self" />
						) : (
							<For each={byOpponent[player].get(opponent)}>
								{(item) => <Result view={props} item={item} />}
							</For>
						),
				}),
			),
			...scoreColumns(props.table),
			tieBreakColumn(props.table, "sonnebornBerger"),
			...performanceColumns(props.table),
		];
	};

	return (
		<For each={props.table.sections}>
			{(section) => (
				<section class="crosstable__section">
					<Show when={section.title}>
						<h2 class="crosstable__section-title">{section.title}</h2>
					</Show>
					<CrosstableTable
						label={section.title ?? "Crosstable"}
						rows={section.rows}
						columns={columns(section)}
						marked={seedPlayers(props.table)}
						scrollElement={props.scrollElement}
					/>
				</section>
			)}
		</For>
	);
}

const allPlayers = (table: Crosstable) => table.players.map((_, i) => i);

/** Players against rounds: who they met, with which colour, and how it
 * ended. */
export function RoundsView(props: CrosstableViewProps) {
	const columns = (): CrosstableColumn[] => {
		const byRound = gamesByRound(props.table);
		const rounds = [...props.table.rounds];
		if (props.table.games.some((game) => game.round === null)) {
			rounds.push(NO_ROUND);
		}
		const rankWidth = String(props.table.players.length).length;
		const width = rankWidth + 1 + largestCell(byRound) * 3;
		return [
			...playerColumns(props.table),
			// Ahead of the rounds, which rarely fit the window.
			...scoreColumns(props.table),
			...rounds.map(
				(round): CrosstableColumn => ({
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
										<Show when={games[index() - 1]?.opponent !== item.opponent}>
											<span
												class="crosstable__opponent"
												title={props.table.players[item.opponent].name}
											>
												{item.opponent + 1}
											</span>
										</Show>
										<Result view={props} item={item} colour />
									</>
								)}
							</For>
						);
					},
				}),
			),
			tieBreakColumn(props.table, "buchholz"),
			...performanceColumns(props.table),
		];
	};

	return (
		<CrosstableTable
			label="Results by round"
			rows={allPlayers(props.table)}
			columns={columns()}
			marked={seedPlayers(props.table)}
			scrollElement={props.scrollElement}
		/>
	);
}

/** Two players, game by game. */
export function MatchView(props: CrosstableViewProps) {
	const columns = (): CrosstableColumn[] => [
		...playerColumns(props.table),
		...scoreColumns(props.table),
		...props.table.games.map(
			(game, index): CrosstableColumn => ({
				id: `game-${game.id}`,
				header: String(index + 1),
				width: 3,
				align: "center",
				render: (player) => (
					<Result
						view={props}
						item={
							player === game.white
								? { game, opponent: game.black, colour: "white" }
								: { game, opponent: game.white, colour: "black" }
						}
						colour
					/>
				),
			}),
		),
		...performanceColumns(props.table),
	];

	return (
		<CrosstableTable
			label="Match"
			rows={allPlayers(props.table)}
			columns={columns()}
			// Both players would be marked, which says nothing.
			marked={new Set()}
			scrollElement={props.scrollElement}
		/>
	);
}

/** Totals only. */
export function ScoresView(props: CrosstableViewProps) {
	const columns = (): CrosstableColumn[] => {
		const { players } = props.table;
		const total = (
			key: "wins" | "draws" | "losses",
			header: string,
		): CrosstableColumn => ({
			id: key,
			header,
			width: 6,
			align: "right",
			render: (player) => players[player][key],
		});
		return [
			...playerColumns(props.table, { team: true }),
			...scoreColumns(props.table),
			total("wins", "Won"),
			total("draws", "Drawn"),
			total("losses", "Lost"),
			{
				id: "share",
				header: "Score",
				title: "Points as a share of the games",
				width: 6,
				align: "right",
				render: (player) => {
					const { score, games } = players[player];
					return games > 0 ? `${Math.round((100 * score) / games)}%` : "–";
				},
			},
			...performanceColumns(props.table),
		];
	};

	return (
		<CrosstableTable
			label="Scores"
			rows={allPlayers(props.table)}
			columns={columns()}
			marked={seedPlayers(props.table)}
			scrollElement={props.scrollElement}
		/>
	);
}
