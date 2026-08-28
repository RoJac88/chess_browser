import { createSignal, Show } from "solid-js";
import { useAction, useDispatch } from "../../actions";
import { extractError } from "../../commands";
import type { GameTagsView } from "../../types";
import { GAME_RESULTS } from "../../types";
import { Button } from "../ui/Button";
import { DialogFooter } from "../ui/DialogFooter";
import { DialogHeader } from "../ui/DialogHeader";
import { FormField } from "../ui/FormField";
import { LabeledTextField } from "../ui/LabeledTextField";
import { Modal } from "../ui/Modal";
import { NumberInput } from "../ui/NumberInput";
import { SelectField } from "../ui/SelectField";
import { StatusMessage } from "../ui/StatusMessage";
import "./SaveGameDialog.css";

interface SaveGameDialogProps {
	dbPath: string;
	gameId: number;
	tags: GameTagsView;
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
	const [saving, setSaving] = createSignal(false);
	const [saveError, setSaveError] = createSignal<string | null>(null);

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
			custom_tags: props.tags.custom_tags,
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
			ariaLabel="Save game"
		>
			<DialogHeader title="Save game" stacked>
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
			</DialogHeader>
			<div class="dialog__body">
				<div class="form-row">
					<LabeledTextField label="White" value={white()} onChange={setWhite} />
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
					<LabeledTextField label="Black" value={black()} onChange={setBlack} />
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
					<LabeledTextField label="Event" value={event()} onChange={setEvent} />
					<LabeledTextField label="Site" value={site()} onChange={setSite} />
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
