import { createSignal, For, Show } from "solid-js";
import { useAction, useDispatch } from "../../actions";
import { extractError } from "../../commands";
import type { DbKind, GameTagsView } from "../../dto";
import { GAME_RESULTS } from "../../dto";
import { INITIAL_FEN } from "../../lib/chess/fen";
import {
	ClipboardIcon,
	DatabaseIcon,
	DeleteIcon,
	NewGameIcon,
	PgnFileIcon,
} from "../icons";
import { Button } from "../ui/Button";
import { DialogFooter } from "../ui/DialogFooter";
import { DialogHeader } from "../ui/DialogHeader";
import { FormField } from "../ui/FormField";
import { IconButton } from "../ui/IconButton";
import { LabeledTextField } from "../ui/LabeledTextField";
import { Modal } from "../ui/Modal";
import { NumberInput } from "../ui/NumberInput";
import { SelectField } from "../ui/SelectField";
import { StatusMessage } from "../ui/StatusMessage";
import { TabsBar } from "../ui/TabsBar";
import "./SaveGameDialog.css";

// Standard PGN tag names plus the position tags. These cannot be stored as
// custom key/value pairs: the standard ones have dedicated fields above, and
// FEN/SetUp reflect the game's starting position (handled read-only).
// `Variant` is deliberately not reserved: a Chess960 start auto-adds an
// editable `Variant "Chess960"` draft tag that the user may keep or delete
// here.
const RESERVED_TAGS = new Set([
	"Event",
	"Site",
	"Date",
	"Round",
	"White",
	"Black",
	"Result",
	"WhiteElo",
	"BlackElo",
	"FEN",
	"SetUp",
]);

interface SaveGameDialogProps {
	dbPath: string;
	gameId: number;
	tags: GameTagsView;
	initialFen: string;
	format: DbKind | "clipboard";
	isNew?: boolean;
	onSave: (tags: GameTagsView) => Promise<void>;
	onSaved: (tags: GameTagsView) => void;
	onCancel: () => void;
}

function parseDate(d: string): [string, string, string] {
	const m = d.match(/^(\d{4}|\?{4})\.(\d{2}|\?{2})\.(\d{2}|\?{2})/);
	if (!m) return ["", "", ""];
	return [
		m[1] === "????" ? "" : m[1],
		m[2] === "??" ? "" : m[2],
		m[3] === "??" ? "" : m[3],
	];
}

function eloText(elo: number | null): string {
	return elo === null ? "" : String(elo);
}

function formatIcon(format: DbKind | "clipboard") {
	if (format === "pgn") return <PgnFileIcon size={16} />;
	if (format === "clipboard") return <ClipboardIcon size={16} />;
	return <DatabaseIcon size={16} />;
}

export function SaveGameDialog(props: SaveGameDialogProps) {
	const dispatch = useDispatch();
	const [white, setWhite] = createSignal(props.tags.white);
	const [black, setBlack] = createSignal(props.tags.black);
	const [whiteElo, setWhiteElo] = createSignal(eloText(props.tags.white_elo));
	const [blackElo, setBlackElo] = createSignal(eloText(props.tags.black_elo));
	const [event, setEvent] = createSignal(props.tags.event);
	const [site, setSite] = createSignal(props.tags.site);
	const [round, setRound] = createSignal(props.tags.round);
	const [initYear, initMonth, initDay] = parseDate(props.tags.date);
	const [year, setYear] = createSignal(initYear);
	const [month, setMonth] = createSignal(initMonth);
	const [day, setDay] = createSignal(initDay);
	const [result, setResult] = createSignal(props.tags.result);
	const [customTags, setCustomTags] = createSignal<[string, string][]>(
		props.tags.custom_tags ?? [],
	);
	const [saving, setSaving] = createSignal(false);
	const [saveError, setSaveError] = createSignal<string | null>(null);
	const [activeTab, setActiveTab] = createSignal<"main" | "tags">("main");
	// The index of the row created by the last "Add tag" click, used to give
	// its Name field focus. -1 means none pending.
	const [focusRow, setFocusRow] = createSignal(-1);

	function updateName(index: number, name: string) {
		setCustomTags((tags) =>
			tags.map((t, i) => (i === index ? [name, t[1]] : t)),
		);
	}

	function updateValue(index: number, value: string) {
		setCustomTags((tags) =>
			tags.map((t, i) => (i === index ? [t[0], value] : t)),
		);
	}

	function removeTag(index: number) {
		setCustomTags((tags) => tags.filter((_, i) => i !== index));
	}

	function addTag() {
		const index = customTags().length;
		setCustomTags((tags) => [...tags, ["", ""]]);
		setFocusRow(index);
	}

	const standardPosition = () => props.initialFen === INITIAL_FEN;

	function parseElo(v: string): number | null {
		const t = v.trim();
		if (t === "") return null;
		const n = parseInt(t, 10);
		return Number.isFinite(n) ? n : null;
	}

	async function handleSave() {
		if (saving()) return;
		setSaving(true);
		setSaveError(null);
		const tags: GameTagsView = {
			white: white(),
			black: black(),
			white_elo: parseElo(whiteElo()),
			black_elo: parseElo(blackElo()),
			event: event(),
			site: site(),
			date: [year() || "????", month() || "??", day() || "??"].join("."),
			round: round(),
			result: result(),
			custom_tags: customTags().filter(([name]) => name.trim() !== ""),
		};
		try {
			await props.onSave(tags);
			props.onSaved(tags);
			props.onCancel();
		} catch (e) {
			setSaveError(extractError(e).message);
		} finally {
			setSaving(false);
		}
	}

	useAction({
		id: "game.save-confirm",
		run: () => void handleSave(),
		allowInEditable: true,
	});
	useAction({ id: "dialog.cancel", run: props.onCancel });

	return (
		<Modal
			onClose={() => dispatch("dialog.cancel")}
			busy={saving()}
			wide
			class="save-game"
			ariaLabel="Save game"
		>
			<DialogHeader title="Save game" stacked>
				<div class="save-game__target">
					<span class="save-game__target-icon">{formatIcon(props.format)}</span>
					<div class="dialog-header__info">
						<span class="dialog-header__info-item" title={props.dbPath}>
							DB: {props.dbPath}
						</span>
						{props.isNew ? (
							<span class="dialog-header__info-item">New game</span>
						) : (
							<span class="dialog-header__info-item">Game #{props.gameId}</span>
						)}
					</div>
				</div>
			</DialogHeader>
			<TabsBar
				value={activeTab()}
				onChange={(tab) => setActiveTab(tab as "main" | "tags")}
				tabs={[
					{ id: "main", label: "Main info" },
					{ id: "tags", label: "Additional tags" },
				]}
			/>
			<div class="dialog__body">
				<div
					class="save-game__panel"
					classList={{ "save-game__panel--hidden": activeTab() !== "main" }}
					role="tabpanel"
					aria-label="Main info"
				>
					<div class="save-game__main">
						<div class="form-row">
							<LabeledTextField
								label="White"
								value={white()}
								onChange={setWhite}
							/>
							<FormField label="Elo" class="form-field--fixed">
								<NumberInput
									defaultValue={whiteElo()}
									value={whiteElo()}
									size="numeric"
									min={0}
									onInput={setWhiteElo}
									ariaLabel="White Elo"
								/>
							</FormField>
						</div>
						<div class="form-row">
							<LabeledTextField
								label="Black"
								value={black()}
								onChange={setBlack}
							/>
							<FormField label="Elo" class="form-field--fixed">
								<NumberInput
									defaultValue={blackElo()}
									value={blackElo()}
									size="numeric"
									min={0}
									onInput={setBlackElo}
									ariaLabel="Black Elo"
								/>
							</FormField>
						</div>
						<div class="form-row">
							<LabeledTextField
								label="Event"
								value={event()}
								onChange={setEvent}
							/>
							<LabeledTextField
								label="Site"
								value={site()}
								onChange={setSite}
							/>
						</div>
						<div class="form-row">
							<LabeledTextField
								label="Round"
								value={round()}
								onChange={setRound}
								class="form-field--round"
							/>
							<FormField label="Year" class="form-field--fixed">
								<NumberInput
									defaultValue={year()}
									value={year()}
									size="date"
									min={0}
									max={9999}
									placeholder="????"
									onInput={setYear}
									ariaLabel="Year"
								/>
							</FormField>
							<FormField label="Month" class="form-field--fixed">
								<NumberInput
									defaultValue={month()}
									value={month()}
									size="date"
									min={1}
									max={12}
									placeholder="??"
									onInput={setMonth}
									ariaLabel="Month"
								/>
							</FormField>
							<FormField label="Day" class="form-field--fixed">
								<NumberInput
									defaultValue={day()}
									value={day()}
									size="date"
									min={1}
									max={31}
									placeholder="??"
									onInput={setDay}
									ariaLabel="Day"
								/>
							</FormField>
							<FormField label="Result" class="form-field--fixed">
								<SelectField
									options={[...GAME_RESULTS]}
									optionValue={(o) => o}
									optionLabel={(o) => o}
									value={result()}
									onChange={(v) => setResult(v ?? "")}
									class="save-game__select"
									ariaLabel="Result"
								/>
							</FormField>
						</div>
					</div>
				</div>
				<div
					class="save-game__panel"
					classList={{ "save-game__panel--hidden": activeTab() !== "tags" }}
					role="tabpanel"
					aria-label="Additional tags"
				>
					<div class="save-game__tags">
						<div class="save-game__custom-row save-game__custom-row--readonly">
							<LabeledTextField
								label="Name"
								value="FEN"
								disabled
								onChange={() => {}}
								class="save-game__tag-input"
							/>
							<LabeledTextField
								label="Value"
								value={props.initialFen}
								disabled
								onChange={() => {}}
								class="save-game__tag-value"
							/>
						</div>
						<Show when={!standardPosition()}>
							<div class="save-game__custom-row save-game__custom-row--readonly">
								<LabeledTextField
									label="Name"
									value="SetUp"
									disabled
									onChange={() => {}}
									class="save-game__tag-input"
								/>
								<LabeledTextField
									label="Value"
									value="1"
									disabled
									onChange={() => {}}
									class="save-game__tag-value"
								/>
							</div>
						</Show>
						<Show
							when={customTags().length > 0}
							fallback={
								<p class="save-game__custom-empty">No additional tags.</p>
							}
						>
							<div class="save-game__custom-list">
								<For each={customTags()}>
									{(tag, index) => {
										const reserved = () =>
											tag[0].trim() !== "" && RESERVED_TAGS.has(tag[0].trim());
										return (
											<div class="save-game__custom-row">
												<LabeledTextField
													label="Name"
													value={tag[0]}
													onChange={(v) => updateName(index(), v)}
													autofocus={index() === focusRow()}
													class="save-game__tag-input"
												/>
												<LabeledTextField
													label="Value"
													value={tag[1]}
													onChange={(v) => updateValue(index(), v)}
													class="save-game__tag-value"
												/>
												<IconButton
													variant="danger"
													class="save-game__tag-remove"
													onClick={() => removeTag(index())}
													aria-label="Remove tag"
												>
													<DeleteIcon size={14} />
												</IconButton>
												<Show when={reserved()}>
													<p class="save-game__tag-warning">
														"{tag[0]}" is a reserved PGN tag and won't be stored
														here.
													</p>
												</Show>
											</div>
										);
									}}
								</For>
							</div>
						</Show>
						<Button
							variant="ghost"
							class="save-game__add-tag"
							onClick={addTag}
							disabled={saving()}
						>
							<NewGameIcon size={14} /> Add tag
						</Button>
					</div>
				</div>
				<Show when={saveError()}>
					<StatusMessage variant="danger" class="status-message--inline">
						{saveError()}
					</StatusMessage>
				</Show>
			</div>
			<DialogFooter>
				<Button
					variant="cancel"
					onClick={() => dispatch("dialog.cancel")}
					disabled={saving()}
				>
					Cancel
				</Button>
				<Button
					variant="primary"
					onClick={() => dispatch("game.save-confirm")}
					disabled={saving()}
				>
					{saving() ? "Saving..." : "Save"}
				</Button>
			</DialogFooter>
		</Modal>
	);
}
