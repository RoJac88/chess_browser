import type { JSX } from "solid-js";
import { createMemo, Show } from "solid-js";
import type {
	CrosstableTeam,
	CrosstableView,
	Encounter,
	TeamTable,
} from "../../commands";
import {
	type Colour,
	describeGame,
	encounterOf,
	formatPoints,
	formatScore,
	pointsFor,
	sideName,
	type TeamBoard,
	teamBoards,
} from "../../lib/crosstable";
import { CloseIcon } from "../icons";
import { Button } from "../ui/Button";
import { IconButton } from "../ui/IconButton";
import { type CrosstableColumn, CrosstableTable } from "./CrosstableTable";
import {
	ColourMark,
	type CrosstableViewProps,
	ELO_WIDTH,
	gameColumns,
	performanceColumns,
	playerColumns,
	roundColumns,
	scoreColumns,
	seedPlayers,
	textWidth,
} from "./columns";

/** What is selected in the table above: the games of a match or a tie, or
 * the players of a team. */
export function DetailsPanel(
	props: CrosstableViewProps & { view: CrosstableView; onClose: () => void },
) {
	const encounter = createMemo(() => {
		const { selection } = props;
		return selection?.kind === "encounter"
			? encounterOf(props.table, props.view, selection.gameId)
			: null;
	});
	const team = createMemo(() => {
		const { selection } = props;
		if (selection?.kind !== "team") return null;
		const teams = props.table.teamTable?.teams ?? [];
		return teams.find((item) => item.name === selection.name) ?? null;
	});

	const panel = (title: JSX.Element, content: JSX.Element) => (
		<section class="crosstable__details" aria-label="Details">
			<header class="crosstable__details-header">
				<h2 class="crosstable__details-title">{title}</h2>
				<IconButton
					size="sm"
					aria-label="Close details"
					title="Close details"
					onClick={() => props.onClose()}
				>
					<CloseIcon size={12} />
				</IconButton>
			</header>
			<div class="crosstable__details-body">{content}</div>
		</section>
	);

	return (
		<>
			<Show when={encounter()}>
				{(found) => {
					const names = () =>
						found().encounter.sides.map((side) => sideName(props.table, side));
					return panel(
						<>
							<span class="crosstable__details-stage">{found().title}</span>{" "}
							{names()[0]} {formatPoints(found().encounter.points)} {names()[1]}
						</>,
						<Show
							when={props.table.teamTable}
							fallback={<TieGames {...props} encounter={found().encounter} />}
						>
							{(teams) => (
								<TeamBoards
									{...props}
									teams={teams()}
									encounter={found().encounter}
								/>
							)}
						</Show>,
					);
				}}
			</Show>
			<Show when={team()}>
				{(found) =>
					panel(found().name, <TeamPlayers {...props} team={found()} />)
				}
			</Show>
		</>
	);
}

/** Never as long as a table that needs the scrolling element. */
const noScrollElement = () => undefined;

/** The games of a tie between two players. */
function TieGames(props: CrosstableViewProps & { encounter: Encounter }) {
	const columns = (): CrosstableColumn[] => {
		const { sides, points, games } = props.encounter;
		return [
			...playerColumns(props.table),
			{
				id: "points",
				header: "Points",
				width: 6,
				align: "right",
				strong: true,
				render: (player) => formatScore(points[sides.indexOf(player)]),
			},
			...gameColumns(
				props,
				games.map((index) => props.table.games[index]),
			),
		];
	};
	return (
		<CrosstableTable
			label="Games"
			rows={props.encounter.sides}
			columns={columns()}
			marked={new Set()}
			scrollElement={noScrollElement}
		/>
	);
}

/** The boards of a team match, the first team on the left. */
function TeamBoards(
	props: CrosstableViewProps & { teams: TeamTable; encounter: Encounter },
) {
	const boards = createMemo(() =>
		teamBoards(props.table, props.teams, props.encounter),
	);
	const seed = createMemo(
		() =>
			new Set(
				boards().flatMap((board, index) =>
					board.game.id === props.table.seedGame ? [index] : [],
				),
			),
	);

	const columns = (): CrosstableColumn[] => {
		const { players } = props.table;
		const name = (at: 0 | 1): CrosstableColumn => {
			const side = props.encounter.sides[at];
			const header = props.teams.teams[side].name;
			return {
				id: `player-${at}`,
				header,
				width:
					textWidth(
						boards().map((board) => players[board.players[at]].name),
						header,
					) + 2,
				render: (board) => {
					const { players: pair, colour } = boards()[board];
					const own: Colour =
						(at === 0) === (colour === "white") ? "white" : "black";
					return (
						<>
							<ColourMark colour={own} />{" "}
							<span title={players[pair[at]].name}>
								{players[pair[at]].name || "Unknown"}
							</span>
						</>
					);
				},
			};
		};
		const elo = (at: 0 | 1): CrosstableColumn => ({
			id: `elo-${at}`,
			header: "Elo",
			width: ELO_WIDTH,
			align: "right",
			render: (board) => players[boards()[board].players[at]].elo,
		});
		return [
			{
				id: "board",
				header: "#",
				title: "Board",
				width: 2,
				align: "right",
				render: (board) => board + 1,
			},
			name(0),
			elo(0),
			{
				id: "result",
				header: "Result",
				width: 6,
				align: "center",
				render: (board) => <BoardResult view={props} board={boards()[board]} />,
			},
			name(1),
			elo(1),
		];
	};

	return (
		<CrosstableTable
			label="Boards"
			rows={boards().map((_, index) => index)}
			columns={columns()}
			marked={seed()}
			scrollElement={noScrollElement}
		/>
	);
}

function BoardResult(props: { view: CrosstableViewProps; board: TeamBoard }) {
	const label = () => describeGame(props.view.table, props.board.game);
	const score = () => {
		const { game, colour } = props.board;
		const own = pointsFor(game.result, colour);
		const other = pointsFor(
			game.result,
			colour === "white" ? "black" : "white",
		);
		return own === "*" ? "*" : `${own}–${other}`;
	};
	return (
		<Button
			variant="ghost"
			size="sm"
			class="crosstable__result"
			title={label()}
			aria-label={label()}
			onClick={() => props.view.onOpenGame(props.board.game.id)}
		>
			{score()}
		</Button>
	);
}

/** A team's players with their results by round. */
function TeamPlayers(props: CrosstableViewProps & { team: CrosstableTeam }) {
	const columns = (): CrosstableColumn[] => [
		...playerColumns(props.table),
		...scoreColumns(props.table),
		...performanceColumns(props.table),
		...roundColumns(props, { opponents: false, players: props.team.players }),
	];
	return (
		<CrosstableTable
			label={props.team.name}
			rows={props.team.players}
			columns={columns()}
			marked={seedPlayers(props.table)}
			scrollElement={noScrollElement}
		/>
	);
}
