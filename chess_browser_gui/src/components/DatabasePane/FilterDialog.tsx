import { createEffect, createSignal, Show } from "solid-js";
import type { GameFilter } from "../../commands";
import { GAME_RESULTS } from "../../commands";
import { ecoBound, ecoInput } from "../../lib/openings";
import { ClearFilterIcon } from "../icons";
import { Button } from "../ui/Button";
import { CheckboxRow } from "../ui/CheckboxRow";
import { FormField } from "../ui/FormField";
import { IconButton } from "../ui/IconButton";
import { LabeledTextField } from "../ui/LabeledTextField";
import { MinMaxField } from "../ui/MinMaxField";
import { Modal } from "../ui/Modal";
import { Section } from "../ui/Section";
import { TabsBar } from "../ui/TabsBar";
import { TextInput } from "../ui/TextInput";
import type { BoardFilterOutput } from "./BoardFilter";
import { BoardFilter } from "./BoardFilter";
import "./FilterDialog.css";

interface FilterFormState {
	white: string;
	black: string;
	ignoreColors: boolean;
	whiteMinElo: string;
	whiteMaxElo: string;
	blackMinElo: string;
	blackMaxElo: string;
	minRatingDiff: string;
	maxRatingDiff: string;
	event: string;
	site: string;
	round: string;
	dateFrom: string;
	dateTo: string;
	result10: boolean;
	result01: boolean;
	resultDraw: boolean;
	resultAny: boolean;
	minMoves: string;
	maxMoves: string;
	ecoFrom: string;
	ecoTo: string;
	opening: string;
}

interface FilterDialogProps {
	onClose: () => void;
	onApply: (filter: GameFilter) => void;
	initialFilter?: GameFilter;
	/** False for PGN sources, which have no position index to filter on. */
	showBoard?: boolean;
}

function emptyState(): FilterFormState {
	return {
		white: "",
		black: "",
		ignoreColors: false,
		whiteMinElo: "",
		whiteMaxElo: "",
		blackMinElo: "",
		blackMaxElo: "",
		minRatingDiff: "",
		maxRatingDiff: "",
		event: "",
		site: "",
		round: "",
		dateFrom: "",
		dateTo: "",
		result10: false,
		result01: false,
		resultDraw: false,
		resultAny: false,
		minMoves: "",
		maxMoves: "",
		ecoFrom: "",
		ecoTo: "",
		opening: "",
	};
}

function stateFromFilter(f: GameFilter): FilterFormState {
	const player = f.player ?? "";
	return {
		white: player || (f.white ?? ""),
		black: player || (f.black ?? ""),
		ignoreColors: (f.ignoreColors ?? false) || player !== "",
		whiteMinElo: f.whiteMinElo?.toString() ?? "",
		whiteMaxElo: f.whiteMaxElo?.toString() ?? "",
		blackMinElo: f.blackMinElo?.toString() ?? "",
		blackMaxElo: f.blackMaxElo?.toString() ?? "",
		minRatingDiff: f.minRatingDiff?.toString() ?? "",
		maxRatingDiff: f.maxRatingDiff?.toString() ?? "",
		event: f.event ?? "",
		site: f.site ?? "",
		round: f.round ?? "",
		dateFrom: f.dateFrom ?? "",
		dateTo: f.dateTo ?? "",
		result10: (f.results ?? []).includes(GAME_RESULTS[0]),
		result01: (f.results ?? []).includes(GAME_RESULTS[1]),
		resultDraw: (f.results ?? []).includes(GAME_RESULTS[2]),
		resultAny: (f.results ?? []).includes(GAME_RESULTS[3]),
		minMoves: f.minMoves?.toString() ?? "",
		maxMoves: f.maxMoves?.toString() ?? "",
		ecoFrom: f.ecoFrom ?? "",
		ecoTo: f.ecoTo ?? "",
		opening: f.opening ?? "",
	};
}

function buildFilter(
	state: FilterFormState,
	boardOutput: BoardFilterOutput | null,
): GameFilter {
	const filter: GameFilter = {};
	if (state.white) filter.white = state.white;
	if (state.black) filter.black = state.black;
	filter.ignoreColors = state.ignoreColors;
	const wm = parseInt(state.whiteMinElo, 10);
	if (!Number.isNaN(wm)) filter.whiteMinElo = wm;
	const wx = parseInt(state.whiteMaxElo, 10);
	if (!Number.isNaN(wx)) filter.whiteMaxElo = wx;
	const bm = parseInt(state.blackMinElo, 10);
	if (!Number.isNaN(bm)) filter.blackMinElo = bm;
	const bx = parseInt(state.blackMaxElo, 10);
	if (!Number.isNaN(bx)) filter.blackMaxElo = bx;
	const rdm = parseInt(state.minRatingDiff, 10);
	if (!Number.isNaN(rdm)) filter.minRatingDiff = rdm;
	const rdx = parseInt(state.maxRatingDiff, 10);
	if (!Number.isNaN(rdx)) filter.maxRatingDiff = rdx;
	if (state.event) filter.event = state.event;
	if (state.site) filter.site = state.site;
	if (state.round) filter.round = state.round;
	if (state.dateFrom) filter.dateFrom = state.dateFrom;
	if (state.dateTo) filter.dateTo = state.dateTo;
	const results: string[] = [];
	if (state.result10) results.push(GAME_RESULTS[0]);
	if (state.result01) results.push(GAME_RESULTS[1]);
	if (state.resultDraw) results.push(GAME_RESULTS[2]);
	if (state.resultAny) results.push(GAME_RESULTS[3]);
	if (results.length > 0) filter.results = results;
	const mm = parseInt(state.minMoves, 10);
	if (!Number.isNaN(mm)) filter.minMoves = mm;
	const mx = parseInt(state.maxMoves, 10);
	if (!Number.isNaN(mx)) filter.maxMoves = mx;
	const ecoFrom = ecoBound(state.ecoFrom, "from");
	if (ecoFrom) filter.ecoFrom = ecoFrom;
	const ecoTo = ecoBound(state.ecoTo, "to");
	if (ecoTo) filter.ecoTo = ecoTo;
	if (state.opening.trim()) filter.opening = state.opening.trim();
	if (boardOutput) {
		filter.boardMode = boardOutput.mode;
		if (boardOutput.mode === "exact" && boardOutput.fen) {
			filter.boardFen = boardOutput.fen;
		} else if (
			boardOutput.mode === "mask" &&
			boardOutput.pieces &&
			boardOutput.pieces.length > 0
		) {
			filter.boardPieces = boardOutput.pieces;
		}
	}
	return filter;
}

function getInitialBoardOutput(f?: GameFilter): BoardFilterOutput | null {
	if (!f) return null;
	if (f.boardMode === "exact" && f.boardFen) {
		return { mode: "exact", fen: f.boardFen };
	}
	if (f.boardMode === "mask" && f.boardPieces && f.boardPieces.length > 0) {
		return { mode: "mask", pieces: f.boardPieces };
	}
	return null;
}

function filterNum(v: string) {
	return v.replace(/[^0-9]/g, "");
}

export function FilterDialog(props: FilterDialogProps) {
	const [state, setState] = createSignal<FilterFormState>(
		props.initialFilter ? stateFromFilter(props.initialFilter) : emptyState(),
	);
	const [activeTab, setActiveTab] = createSignal("metadata");
	const [boardOutput, setBoardOutput] = createSignal<BoardFilterOutput | null>(
		getInitialBoardOutput(props.initialFilter),
	);

	createEffect(() => {
		if (props.initialFilter) {
			setState(stateFromFilter(props.initialFilter));
			setBoardOutput(getInitialBoardOutput(props.initialFilter));
		}
	});

	const initialBoardOutput = () => getInitialBoardOutput(props.initialFilter);

	const patch = (partial: Partial<FilterFormState>) => {
		setState((prev) => ({ ...prev, ...partial }));
	};

	const s = () => state();

	return (
		<Modal
			onClose={props.onClose}
			size="lg"
			class="filter-dialog"
			title="Filter games"
			subtitle="Show only games matching every field you fill in."
			footer={
				<>
					<Button variant="cancel" onClick={props.onClose}>
						Cancel
					</Button>
					<Button
						variant="primary"
						onClick={() => {
							props.onApply(buildFilter(s(), boardOutput()));
							props.onClose();
						}}
					>
						Apply
					</Button>
				</>
			}
		>
			<Show when={props.showBoard !== false}>
				<TabsBar
					value={activeTab()}
					onChange={setActiveTab}
					tabs={[
						{ id: "metadata", label: "Game details" },
						{ id: "board", label: "Position" },
					]}
				/>
			</Show>
			<Show when={activeTab() === "metadata"}>
				<div class="dialog__body">
					<Section title="Players">
						<div class="filter-dialog__players">
							<LabeledTextField
								label="White"
								value={s().white}
								onChange={(v) => patch({ white: v })}
								placeholder="Any player"
								autofocus
							/>
							<FormField label="White rating">
								<MinMaxField
									min={s().whiteMinElo}
									max={s().whiteMaxElo}
									minPlaceholder="Min"
									maxPlaceholder="Max"
									onMinChange={(v) => patch({ whiteMinElo: filterNum(v) })}
									onMaxChange={(v) => patch({ whiteMaxElo: filterNum(v) })}
								/>
							</FormField>
							<LabeledTextField
								label="Black"
								value={s().black}
								onChange={(v) => patch({ black: v })}
								placeholder="Any player"
							/>
							<FormField label="Black rating">
								<MinMaxField
									min={s().blackMinElo}
									max={s().blackMaxElo}
									minPlaceholder="Min"
									maxPlaceholder="Max"
									onMinChange={(v) => patch({ blackMinElo: filterNum(v) })}
									onMaxChange={(v) => patch({ blackMaxElo: filterNum(v) })}
								/>
							</FormField>
							<div class="filter-dialog__ignore-colors">
								<CheckboxRow
									checked={s().ignoreColors}
									onChange={(checked) => patch({ ignoreColors: checked })}
									label="Match names on either color"
								/>
							</div>
							<FormField label="Rating difference">
								<MinMaxField
									min={s().minRatingDiff}
									max={s().maxRatingDiff}
									minPlaceholder="Min"
									maxPlaceholder="Max"
									onMinChange={(v) => patch({ minRatingDiff: filterNum(v) })}
									onMaxChange={(v) => patch({ maxRatingDiff: filterNum(v) })}
								/>
							</FormField>
						</div>
					</Section>

					<Section title="Event">
						<div class="form-row">
							<LabeledTextField
								label="Event"
								value={s().event}
								onChange={(v) => patch({ event: v })}
								placeholder="Any"
							/>
							<LabeledTextField
								label="Site"
								value={s().site}
								onChange={(v) => patch({ site: v })}
								placeholder="Any"
							/>
							<LabeledTextField
								label="Round"
								value={s().round}
								onChange={(v) => patch({ round: v })}
								placeholder="Any"
							/>
						</div>
					</Section>

					<Section title="Opening">
						<div class="filter-dialog__opening-row">
							<FormField label="ECO" hint="B alone covers B00 to B99.">
								<div class="form-range">
									<TextInput
										class="filter-dialog__eco-input"
										value={s().ecoFrom}
										placeholder="A00"
										aria-label="First ECO code"
										onInput={(e) => {
											const value = ecoInput(e.currentTarget.value);
											e.currentTarget.value = value;
											patch({ ecoFrom: value });
										}}
									/>
									<span class="form-range__separator" aria-hidden="true">
										–
									</span>
									<TextInput
										class="filter-dialog__eco-input"
										value={s().ecoTo}
										placeholder="E99"
										aria-label="Last ECO code"
										onInput={(e) => {
											const value = ecoInput(e.currentTarget.value);
											e.currentTarget.value = value;
											patch({ ecoTo: value });
										}}
									/>
								</div>
							</FormField>
							<LabeledTextField
								label="Name"
								value={s().opening}
								onChange={(v) => patch({ opening: v })}
								placeholder="Any, e.g. Najdorf"
							/>
						</div>
					</Section>

					<Section title="Date and length">
						<div class="filter-dialog__date-row">
							<FormField label="From">
								<TextInput
									type="date"
									value={s().dateFrom}
									onChange={(e) => patch({ dateFrom: e.currentTarget.value })}
								/>
							</FormField>
							<FormField
								label="To"
								action={
									<IconButton
										title="Clear dates"
										aria-label="Clear dates"
										disabled={!s().dateFrom && !s().dateTo}
										onClick={() => patch({ dateFrom: "", dateTo: "" })}
									>
										<ClearFilterIcon size={14} />
									</IconButton>
								}
							>
								<TextInput
									type="date"
									value={s().dateTo}
									onChange={(e) => patch({ dateTo: e.currentTarget.value })}
								/>
							</FormField>
							<FormField label="Moves">
								<MinMaxField
									min={s().minMoves}
									max={s().maxMoves}
									minPlaceholder="Min"
									maxPlaceholder="Max"
									onMinChange={(v) => patch({ minMoves: filterNum(v) })}
									onMaxChange={(v) => patch({ maxMoves: filterNum(v) })}
								/>
							</FormField>
						</div>
					</Section>

					<Section title="Result">
						<div class="checkbox-list checkbox-list--inline">
							<CheckboxRow
								checked={s().result10}
								onChange={(checked) => patch({ result10: checked })}
								label={GAME_RESULTS[0]}
							/>
							<CheckboxRow
								checked={s().result01}
								onChange={(checked) => patch({ result01: checked })}
								label={GAME_RESULTS[1]}
							/>
							<CheckboxRow
								checked={s().resultDraw}
								onChange={(checked) => patch({ resultDraw: checked })}
								label={GAME_RESULTS[2]}
							/>
							<CheckboxRow
								checked={s().resultAny}
								onChange={(checked) => patch({ resultAny: checked })}
								label={GAME_RESULTS[3]}
							/>
						</div>
					</Section>
				</div>
			</Show>
			<Show when={activeTab() === "board"}>
				<BoardFilter
					initialBoard={initialBoardOutput()}
					onChange={setBoardOutput}
				/>
			</Show>
		</Modal>
	);
}
