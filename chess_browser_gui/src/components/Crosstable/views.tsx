import { For, Show } from "solid-js";
import type { Crosstable, GridSection } from "../../commands";
import { gamesByOpponent, largestCell } from "../../lib/crosstable";
import { type CrosstableColumn, CrosstableTable } from "./CrosstableTable";
import {
	type CrosstableViewProps,
	gameColumns,
	performanceColumns,
	playerColumns,
	Result,
	roundColumns,
	scoreColumns,
	seedPlayers,
	tieBreakColumn,
} from "./columns";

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
	const columns = (): CrosstableColumn[] => [
		...playerColumns(props.table),
		// Ahead of the rounds, which rarely fit the window.
		...scoreColumns(props.table),
		...roundColumns(props, { opponents: true }),
		tieBreakColumn(props.table, "buchholz"),
		...performanceColumns(props.table),
	];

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
		...gameColumns(props, props.table.games),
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
