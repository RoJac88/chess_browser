import { For, Show } from "solid-js";
import type { Encounter, GridSection, TeamTable } from "../../commands";
import {
	formatPoints,
	formatScore,
	formatTieBreak,
	largestCell,
	matchesBy,
	type TeamResult,
} from "../../lib/crosstable";
import { Button } from "../ui/Button";
import { type CrosstableColumn, CrosstableTable } from "./CrosstableTable";
import { type CrosstableViewProps, textWidth } from "./columns";

type TeamViewProps = CrosstableViewProps & { teams: TeamTable };

/** The teams of the game the table was opened from. */
function seedTeams(props: TeamViewProps): ReadonlySet<number> {
	const { games, seedGame } = props.table;
	const seed = games.findIndex((game) => game.id === seedGame);
	const match = props.teams.matches.find(({ encounter }) =>
		encounter.games.includes(seed),
	);
	return new Set(match?.encounter.sides);
}

const firstGame = (props: TeamViewProps, encounter: Encounter) =>
	props.table.games[encounter.games[0]].id;

/** One team's board points in a match. */
function MatchResult(props: { view: TeamViewProps; result: TeamResult }) {
	const own = () => props.result.encounter.points[props.result.side];
	const other = () => props.result.encounter.points[1 - props.result.side];
	const name = (team: number) => props.view.teams.teams[team].name;
	const label = () => {
		const { encounter } = props.result;
		const [first, second] = encounter.sides;
		return `${name(first)} ${formatPoints(encounter.points)} ${name(second)}`;
	};
	const has = (gameId: number) =>
		props.result.encounter.games.some(
			(index) => props.view.table.games[index].id === gameId,
		);
	const selected = () => {
		const { selection } = props.view;
		return selection?.kind === "encounter" && has(selection.gameId);
	};
	return (
		<Button
			variant="ghost"
			size="sm"
			class="crosstable__result"
			classList={{
				"crosstable__result--win": own() > other(),
				"crosstable__result--loss": own() < other(),
				"crosstable__result--seed": has(props.view.table.seedGame),
				"crosstable__result--selected": selected(),
			}}
			title={label()}
			aria-label={label()}
			aria-pressed={selected()}
			onClick={() =>
				props.view.onSelect({
					kind: "encounter",
					gameId: firstGame(props.view, props.result.encounter),
				})
			}
		>
			{formatScore(own())}
		</Button>
	);
}

function teamColumns(props: TeamViewProps): CrosstableColumn[] {
	const { teams } = props.teams;
	const selected = (name: string) =>
		props.selection?.kind === "team" && props.selection.name === name;
	return [
		{
			id: "rank",
			header: "#",
			width: Math.max(2, String(teams.length).length),
			align: "right",
			render: (team) => team + 1,
		},
		{
			id: "team",
			header: "Team",
			width: textWidth(
				teams.map((team) => team.name),
				"Team",
			),
			render: (team) => (
				<Button
					variant="ghost"
					size="sm"
					class="crosstable__name"
					title={teams[team].name}
					aria-pressed={selected(teams[team].name)}
					onClick={() =>
						props.onSelect({ kind: "team", name: teams[team].name })
					}
				>
					<span class="crosstable__side-name">{teams[team].name}</span>
				</Button>
			),
		},
	];
}

function pointColumns({ teams }: TeamViewProps): CrosstableColumn[] {
	return [
		{
			id: "match-points",
			header: "MP",
			title: "Match points: two for a won match, one for a drawn one",
			width: 4,
			align: "right",
			strong: true,
			render: (team) => teams.teams[team].matchPoints,
		},
		{
			id: "board-points",
			header: "BP",
			title: "Board points",
			width: 5,
			align: "right",
			render: (team) => formatScore(teams.teams[team].boardPoints),
		},
	];
}

/** Teams against teams. */
export function TeamGridView(props: TeamViewProps) {
	const columns = (section: GridSection): CrosstableColumn[] => {
		const cells = matchesBy(props.teams, "opponent");
		const width = Math.max(3, largestCell(cells) * 3);
		return [
			...teamColumns(props),
			// Ahead of the opponents, who rarely all fit the window.
			...pointColumns(props),
			...section.columns.map(
				(opponent, index): CrosstableColumn => ({
					id: `opponent-${opponent}`,
					header: String(index + 1),
					title: props.teams.teams[opponent].name,
					width,
					align: "center",
					render: (team) =>
						team === opponent ? (
							<span class="crosstable__self" />
						) : (
							<For each={cells[team].get(opponent)}>
								{(result) => <MatchResult view={props} result={result} />}
							</For>
						),
				}),
			),
		];
	};

	return (
		<For each={props.teams.sections}>
			{(section) => (
				<section class="crosstable__section">
					<Show when={section.title}>
						<h2 class="crosstable__section-title">{section.title}</h2>
					</Show>
					<CrosstableTable
						label={section.title ?? "Team crosstable"}
						rows={section.rows}
						columns={columns(section)}
						marked={seedTeams(props)}
						scrollElement={props.scrollElement}
					/>
				</section>
			)}
		</For>
	);
}

/** Teams against rounds: whom they met and the board points they made. */
export function TeamRoundsView(props: TeamViewProps) {
	const columns = (): CrosstableColumn[] => {
		const { teams, rounds, format } = props.teams;
		const cells = matchesBy(props.teams, "round");
		const width =
			String(teams.length).length + 1 + Math.max(3, largestCell(cells) * 3);
		const total = (
			key: "wins" | "draws" | "losses",
			header: string,
		): CrosstableColumn => ({
			id: key,
			header,
			width: 5,
			align: "right",
			render: (team) => teams[team][key],
		});
		return [
			...teamColumns(props),
			...pointColumns(props),
			...rounds.map(
				(round): CrosstableColumn => ({
					id: `round-${round}`,
					header: String(round),
					title: `Round ${round}`,
					width,
					align: "center",
					render: (team) => (
						<For each={cells[team].get(round)}>
							{(result) => (
								<>
									<span
										class="crosstable__opponent"
										title={teams[result.opponent].name}
									>
										{result.opponent + 1}
									</span>
									<MatchResult view={props} result={result} />
								</>
							)}
						</For>
					),
				}),
			),
			total("wins", "Won"),
			total("draws", "Drawn"),
			total("losses", "Lost"),
			...(format === "swiss"
				? [
						{
							id: "sonneborn-berger",
							header: "SB",
							title:
								"Olympiad Sonneborn-Berger: board points against each opponent times its match points",
							width: 6,
							align: "right" as const,
							render: (team: number) =>
								formatTieBreak(teams[team].sonnebornBerger),
						},
					]
				: []),
		];
	};

	return (
		<CrosstableTable
			label="Team results by round"
			rows={props.teams.teams.map((_, index) => index)}
			columns={columns()}
			marked={seedTeams(props)}
			scrollElement={props.scrollElement}
		/>
	);
}
