import { createEffect, createMemo, createSignal, For, Show } from "solid-js";
import type { Knockout, KnockoutTie } from "../../commands";
import {
	formatPoints,
	formatScore,
	isLargeBracket,
	layoutBracket,
	openingStage,
	sideName,
} from "../../lib/crosstable";
import { ChevronLeftIcon, ChevronRightIcon } from "../icons";
import { Button } from "../ui/Button";
import { IconButton } from "../ui/IconButton";
import type { CrosstableViewProps } from "./columns";

const CARD_WIDTH = 208;
const CARD_HEIGHT = 52;
const ROW_HEIGHT = 64;
const COLUMN_WIDTH = CARD_WIDTH + 32;

/** The stages of a knockout from left to right, each tie joined to the one
 * its winner went on to. */
export function BracketView(
	props: CrosstableViewProps & { knockout: Knockout },
) {
	const seedTie = createMemo(() => {
		const { games, seedGame } = props.table;
		const seed = games.findIndex((game) => game.id === seedGame);
		return props.knockout.ties.findIndex((tie) =>
			tie.encounter.games.includes(seed),
		);
	});
	const [chosenStage, setChosenStage] = createSignal(
		openingStage(
			props.knockout.ties,
			props.knockout.ties[seedTie()]?.stage ?? 0,
		),
	);
	const lastStage = () => props.knockout.stages.length - 1;
	// A reload can leave fewer stages than before.
	const firstStage = () => Math.min(chosenStage(), lastStage());
	const canMove = createMemo(() => isLargeBracket(props.knockout.ties));
	const layout = createMemo(() =>
		layoutBracket(props.knockout.ties, firstStage()),
	);
	const shown = (tie: KnockoutTie) => tie.stage >= firstStage();
	const left = (tie: KnockoutTie) => (tie.stage - firstStage()) * COLUMN_WIDTH;
	const middle = (index: number) => layout().middle[index] * ROW_HEIGHT;

	// A large bracket opens at the tie it was asked for.
	let shownAtSeed = false;
	createEffect(() => {
		const scroller = props.scrollElement();
		const tie = props.knockout.ties[seedTie()];
		if (!scroller || !tie || shownAtSeed) return;
		shownAtSeed = true;
		scroller.scrollTo({
			left: left(tie) - (scroller.clientWidth - CARD_WIDTH) / 2,
			top: middle(seedTie()) - scroller.clientHeight / 2,
		});
	});

	const isSelected = (tie: KnockoutTie) => {
		const { selection } = props;
		return (
			selection?.kind === "encounter" &&
			tie.encounter.games.some(
				(index) => props.table.games[index].id === selection.gameId,
			)
		);
	};
	/** The heading above the first of a stage's matches between losers. */
	const heading = (tie: KnockoutTie, index: number) => {
		if (tie.thirdPlace) return "Third place";
		const before = props.knockout.ties[index - 1];
		const first = !before?.secondary || before.stage !== tie.stage;
		return tie.secondary && first ? "Other matches" : null;
	};
	const connector = (tie: KnockoutTie, index: number) => {
		if (tie.next === null || !shown(tie)) return "";
		const next = props.knockout.ties[tie.next];
		const turn = left(next) - (COLUMN_WIDTH - CARD_WIDTH) / 2;
		return `M${left(tie) + CARD_WIDTH} ${middle(index)}H${turn}V${middle(tie.next)}H${left(next)}`;
	};

	const width = () =>
		(lastStage() - firstStage() + 1) * COLUMN_WIDTH -
		(COLUMN_WIDTH - CARD_WIDTH);
	const height = () => layout().rows * ROW_HEIGHT;

	return (
		<div class="crosstable__bracket" style={{ width: `${width()}px` }}>
			<div class="crosstable__stages">
				<For each={props.knockout.stages}>
					{(stage, index) => (
						<Show when={index() >= firstStage()}>
							<div
								class="crosstable__stage"
								style={{ width: `${COLUMN_WIDTH}px` }}
							>
								<Show when={canMove() && index() === firstStage()}>
									<IconButton
										size="sm"
										title="Show the stage before"
										aria-label="Show the stage before"
										disabled={firstStage() === 0}
										onClick={() => setChosenStage(firstStage() - 1)}
									>
										<ChevronLeftIcon size={11} />
									</IconButton>
									<IconButton
										size="sm"
										title="Start with the next stage"
										aria-label="Start with the next stage"
										disabled={firstStage() === lastStage()}
										onClick={() => setChosenStage(firstStage() + 1)}
									>
										<ChevronRightIcon size={11} />
									</IconButton>
								</Show>
								<h2 class="crosstable__stage-title">{stage}</h2>
							</div>
						</Show>
					)}
				</For>
			</div>
			<div class="crosstable__ties" style={{ height: `${height()}px` }}>
				<svg
					class="crosstable__connectors"
					width={width()}
					height={height()}
					aria-hidden="true"
				>
					<For each={props.knockout.ties}>
						{(tie, index) => <path d={connector(tie, index())} />}
					</For>
				</svg>
				<For each={props.knockout.ties}>
					{(tie, index) => (
						<Show when={shown(tie)}>
							<div
								class="crosstable__tie"
								style={{
									left: `${left(tie)}px`,
									top: `${middle(index()) - CARD_HEIGHT / 2}px`,
									width: `${CARD_WIDTH}px`,
								}}
							>
								<Show when={heading(tie, index())}>
									{(text) => <h3 class="crosstable__tie-heading">{text()}</h3>}
								</Show>
								<Button
									class="crosstable__card"
									classList={{
										"crosstable__card--seed": index() === seedTie(),
										"crosstable__card--selected": isSelected(tie),
									}}
									style={{ height: `${CARD_HEIGHT}px` }}
									aria-pressed={isSelected(tie)}
									aria-label={tieLabel(props, tie)}
									onClick={() =>
										props.onSelect({
											kind: "encounter",
											gameId: props.table.games[tie.encounter.games[0]].id,
										})
									}
								>
									<For each={tie.encounter.sides}>
										{(side, at) => (
											<span
												class="crosstable__side"
												classList={{
													"crosstable__side--winner": tie.decided && at() === 0,
													"crosstable__side--loser": tie.decided && at() === 1,
												}}
											>
												<span
													class="crosstable__side-name"
													title={sideName(props.table, side)}
												>
													{sideName(props.table, side)}
												</span>
												<span>{formatScore(tie.encounter.points[at()])}</span>
											</span>
										)}
									</For>
								</Button>
							</div>
						</Show>
					)}
				</For>
			</div>
		</div>
	);
}

function tieLabel(
	props: CrosstableViewProps & { knockout: Knockout },
	tie: KnockoutTie,
): string {
	const [first, second] = tie.encounter.sides.map((side) =>
		sideName(props.table, side),
	);
	const stage = tie.thirdPlace
		? "Third place"
		: props.knockout.stages[tie.stage];
	return `${stage}: ${first} ${formatPoints(tie.encounter.points)} ${second}`;
}
