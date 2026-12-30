import {
	createEffect,
	createMemo,
	createResource,
	createSignal,
	Match,
	onMount,
	Show,
	Switch,
} from "solid-js";
import { events } from "../../bindings";
import {
	type Crosstable,
	type CrosstableView,
	extractError,
	loadCrosstable,
} from "../../commands";
import { useTauriEvent } from "../../lib/composables";
import {
	describeBasis,
	formatDates,
	formatLabel,
	type Selection,
	viewLabel,
} from "../../lib/crosstable";
import { pluralize } from "../../lib/format";
import type { CrosstableParams } from "../../lib/location";
import { openStoredGameWindow, setCurrentWindowTitle } from "../../webview";
import { Badge } from "../ui/Badge";
import { Button } from "../ui/Button";
import { EmptyState } from "../ui/EmptyState";
import { LoadingState } from "../ui/LoadingState";
import { SegmentedControl } from "../ui/SegmentedControl";
import { StatusMessage } from "../ui/StatusMessage";
import { BracketView } from "./BracketView";
import { DetailsPanel } from "./DetailsPanel";
import { TeamGridView, TeamRoundsView } from "./teamViews";
import { GridView, MatchView, RoundsView, ScoresView } from "./views";
import "./Crosstable.css";

/** The tournament a game belongs to, as a table of its results. */
export function CrosstableWindow(props: CrosstableParams) {
	const [table, { refetch }] = createResource(() =>
		loadCrosstable(props.dbPath, props.gameId),
	);
	useTauriEvent(events.gamesChanged, (payload) => {
		if (payload.path === props.dbPath) void refetch();
	});

	// Resources wrap thrown values that aren't an Error, as here.
	const loadError = () =>
		extractError(table.error?.cause ?? table.error).message;

	return (
		<div class="crosstable">
			<Switch>
				<Match when={table.error}>
					<EmptyState
						message={
							<div class="crosstable__error">
								<span>The crosstable could not be loaded: {loadError()}</span>
								<Button onClick={() => void refetch()}>Try again</Button>
							</div>
						}
					/>
				</Match>
				{/* `latest` keeps the table on screen while it reloads. */}
				<Match when={table.latest}>
					{(loaded) => <LoadedCrosstable {...props} table={loaded()} />}
				</Match>
				<Match when={table.loading}>
					<LoadingState label="Collecting the tournament's games…" />
				</Match>
			</Switch>
		</div>
	);
}

function LoadedCrosstable(props: CrosstableParams & { table: Crosstable }) {
	let scrollRef: HTMLDivElement | undefined;
	// Handed on only when mounted: the table's virtualizer can't observe an
	// element that is not in the document yet.
	const [scrollElement, setScrollElement] = createSignal<HTMLElement>();
	onMount(() => setScrollElement(scrollRef));
	const [chosenView, setChosenView] = createSignal<CrosstableView | null>(null);
	const view = createMemo(() => {
		const chosen = chosenView();
		return chosen && props.table.views.includes(chosen)
			? chosen
			: props.table.defaultView;
	});
	/** Whether there is anything to show the details of. */
	const hasDetails = () =>
		["knockout", "teamGrid", "teamRounds"].includes(view());
	// Starts with the match that the game was played in.
	const [selection, setSelection] = createSignal<Selection | null>({
		kind: "encounter",
		gameId: props.table.seedGame,
	});
	const title = () => props.table.event || "Unnamed event";
	createEffect(() => void setCurrentWindowTitle(`${title()} – crosstable`));

	const facts = () => {
		const { site, dateFrom, dateTo, players, games, teamTable } = props.table;
		const teams = teamTable?.teams.length;
		return [
			site,
			formatDates(dateFrom, dateTo),
			teams && `${teams.toLocaleString()} ${pluralize(teams, "team")}`,
			`${players.length.toLocaleString()} ${pluralize(players.length, "player")}`,
			`${games.length.toLocaleString()} ${pluralize(games.length, "game")}`,
		].filter(Boolean);
	};

	const viewProps = {
		get table() {
			return props.table;
		},
		onOpenGame: (gameId: number) =>
			openStoredGameWindow({
				kind: "database",
				path: props.dbPath,
				format: props.format,
				gameId,
			}),
		get selection() {
			return selection();
		},
		onSelect: setSelection,
		scrollElement,
	};

	return (
		<>
			<header class="crosstable__header">
				<div class="crosstable__heading">
					<h1 class="crosstable__title">
						<span class="crosstable__event" title={title()}>
							{title()}
						</span>
						<Badge variant="neutral">{formatLabel(props.table)}</Badge>
					</h1>
					<p class="crosstable__facts">{facts().join(" · ")}</p>
				</div>
				<Show when={props.table.views.length > 1}>
					<SegmentedControl
						ariaLabel="View as"
						options={props.table.views.map((value) => ({
							value,
							label: viewLabel(props.table, value),
						}))}
						value={view()}
						onChange={setChosenView}
					/>
				</Show>
			</header>
			<Show when={props.table.unnamedEvent}>
				<StatusMessage class="crosstable__notice">
					{props.table.games.length > 1
						? "These games don't name their event. They were matched by place, date and opponents, so some may be missing or belong to another event."
						: "This game doesn't name its event, and no other games could be matched to it by place, date and opponents."}
				</StatusMessage>
			</Show>
			<Show when={props.table.teamsMissing}>
				<StatusMessage class="crosstable__notice">
					{props.format === "chessbase"
						? "This looks like a team event, but the teams of a ChessBase database can't be read yet."
						: "This looks like a team event, but its games don't name the teams."}{" "}
					The table ranks the players individually.
				</StatusMessage>
			</Show>
			<div class="crosstable__scroll" ref={scrollRef}>
				<Switch fallback={<ScoresView {...viewProps} />}>
					<Match when={view() === "grid"}>
						<GridView {...viewProps} />
					</Match>
					<Match when={view() === "swiss"}>
						<RoundsView {...viewProps} />
					</Match>
					<Match when={view() === "match"}>
						<MatchView {...viewProps} />
					</Match>
					<Match when={view() === "knockout" && props.table.knockout}>
						{(knockout) => <BracketView {...viewProps} knockout={knockout()} />}
					</Match>
					<Match when={view() === "teamGrid" && props.table.teamTable}>
						{(teams) => <TeamGridView {...viewProps} teams={teams()} />}
					</Match>
					<Match when={view() === "teamRounds" && props.table.teamTable}>
						{(teams) => <TeamRoundsView {...viewProps} teams={teams()} />}
					</Match>
				</Switch>
			</div>
			<Show when={hasDetails()}>
				<DetailsPanel
					{...viewProps}
					view={view()}
					onClose={() => setSelection(null)}
				/>
			</Show>
			<footer class="crosstable__footer">{describeBasis(props.table)}</footer>
		</>
	);
}
