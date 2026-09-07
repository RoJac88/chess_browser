import { createMemo, createSignal, Show } from "solid-js";
import { useAction, useDispatch } from "../../actions";
import type { EngineConfig } from "../../commands";
import { WRITE_EVAL_POLICIES } from "../../lib/evaluation";
import { showError } from "../../notify";
import { useConfig } from "../../stores/configStore";
import { useGameViewerConfig } from "../../stores/gameViewerConfigStore";
import { EngineDialog } from "../Engines/EngineDialog";
import type { Engine } from "../Engines/types";
import { GearIcon } from "../icons";
import { Button } from "../ui/Button";
import { CheckboxRow } from "../ui/CheckboxRow";
import { DialogFooter } from "../ui/DialogFooter";
import { DialogHeader } from "../ui/DialogHeader";
import { Field } from "../ui/Field";
import { Modal } from "../ui/Modal";
import { NumberInput } from "../ui/NumberInput";
import { Section } from "../ui/Section";
import { SelectField } from "../ui/SelectField";
import "./EngineSettingsModal.css";

const DEFAULT_LINES = 1;
const MAX_LINES = 12;

export interface EngineSettingsPayload {
	selectedIndex: number | null;
	maxDepth: number;
	stopAtMaxDepth: boolean;
	writeEvalPolicy: string | null;
	lines: number;
}

interface EngineSettingsModalProps {
	onSave: (payload: EngineSettingsPayload) => void;
	onEngineConfigSaved: (engine: EngineConfig, index: number) => void;
	onClose: () => void;
}

function parseMaxDepth(raw: string): number {
	const parsed = Number.parseInt(raw, 10);
	return Number.isNaN(parsed) || parsed < 1 ? 1 : parsed;
}

function parseLines(raw: string): number {
	const parsed = Number.parseInt(raw, 10);
	return Number.isNaN(parsed)
		? DEFAULT_LINES
		: Math.max(1, Math.min(MAX_LINES, parsed));
}

export function EngineSettingsModal(props: EngineSettingsModalProps) {
	const dispatch = useDispatch();
	useAction({ id: "dialog.cancel", run: props.onClose });
	const configStore = useGameViewerConfig();
	const globalConfig = useConfig();
	const [showConfigDialog, setShowConfigDialog] = createSignal(false);

	const [selectedDraftIndex, setSelectedDraftIndex] = createSignal(
		configStore.selectedEngineIndex(),
	);
	const [maxDepthText, setMaxDepthText] = createSignal(
		String(configStore.maxDepth()),
	);
	const [stopAtMaxDepthDraft, setStopAtMaxDepthDraft] = createSignal(
		configStore.stopAtMaxDepth(),
	);
	const [writeEvalPolicyDraft, setWriteEvalPolicyDraft] = createSignal(
		configStore.writeEvalPolicy(),
	);
	const [linesText, setLinesText] = createSignal(String(configStore.lines()));

	const engineOptions = createMemo(() =>
		configStore.enginesList().map((engine, index) => ({ engine, index })),
	);

	const selectedEngine = createMemo(() => {
		const index = selectedDraftIndex();
		if (index == null) return null;
		return configStore.enginesList()[index] ?? null;
	});

	const handleSave = () => {
		props.onSave({
			selectedIndex: selectedDraftIndex(),
			maxDepth: parseMaxDepth(maxDepthText()),
			stopAtMaxDepth: stopAtMaxDepthDraft(),
			writeEvalPolicy: writeEvalPolicyDraft(),
			lines: parseLines(linesText()),
		});
		props.onClose();
	};

	const handleConfigSave = async (data: Omit<Engine, "id">) => {
		const index = selectedDraftIndex();
		if (index == null) return;
		const engines = globalConfig.config()?.engines ?? [];
		const next = engines.map((engine, i) => (i === index ? data : engine));
		const saved = await globalConfig.save({ engines: next });
		if (!saved) {
			showError(
				"Failed to save engine config",
				"Configuration could not be persisted",
			);
			return;
		}
		configStore.setEnginesList(next);
		props.onEngineConfigSaved(data, index);
	};

	return (
		<Modal
			onClose={() => dispatch("dialog.cancel")}
			class="engine-settings-modal"
			ariaLabel="Engine settings"
		>
			<DialogHeader title="Engine settings" close={props.onClose} />

			<div class="dialog__body">
				<Section
					title="Engine"
					description="Choose which engine this window loads."
				>
					<Field
						label="Loaded engine"
						action={
							<Button
								class="field__action-button"
								onClick={() => setShowConfigDialog(true)}
								disabled={!selectedEngine()}
								title="Configure the loaded engine"
							>
								<div class="settings-modal__config-inner">
									<GearIcon size={14} />
									Config
								</div>
							</Button>
						}
					>
						<SelectField
							options={engineOptions()}
							optionValue={(option) => option.index}
							optionLabel={(option) => option.engine.name}
							placeholder="Select an engine"
							value={
								engineOptions().find(
									(option) => option.index === selectedDraftIndex(),
								) ?? null
							}
							onChange={(option) => {
								if (option != null) setSelectedDraftIndex(option.index);
							}}
							ariaLabel="Loaded engine"
						/>
					</Field>
					<p class="engine-settings-modal__tip">
						Engine configuration is shared with the settings page and saved
						globally.
					</p>
				</Section>

				<Section
					title="Analysis"
					description="Analysis behavior for this window only."
				>
					<Field label="Max depth">
						<NumberInput
							defaultValue={maxDepthText()}
							min={1}
							onInput={setMaxDepthText}
							ariaLabel="Max depth"
						/>
					</Field>

					<Field label="Stop at max depth">
						<CheckboxRow
							checked={stopAtMaxDepthDraft()}
							onChange={setStopAtMaxDepthDraft}
							label="Stop analyzing once the max depth is reached"
						/>
					</Field>

					<Field label="Lines">
						<NumberInput
							defaultValue={linesText()}
							min={1}
							max={MAX_LINES}
							onInput={setLinesText}
							ariaLabel="Number of lines"
						/>
					</Field>
					<p class="engine-settings-modal__tip">
						Number of lines to show. Overrides the MultiPV value of the loaded
						engine.
					</p>
				</Section>

				<Section
					title="Eval comments"
					description="How evaluations are written to the move comments."
				>
					<Field label="Write eval policy">
						<SelectField
							options={[...WRITE_EVAL_POLICIES]}
							optionValue={(policy) => policy.value}
							optionLabel={(policy) => policy.label}
							value={
								WRITE_EVAL_POLICIES.find(
									(policy) => policy.value === writeEvalPolicyDraft(),
								) ?? WRITE_EVAL_POLICIES[2]
							}
							onChange={(policy) =>
								setWriteEvalPolicyDraft(policy?.value ?? null)
							}
							ariaLabel="Write eval policy"
						/>
					</Field>
				</Section>
			</div>

			<DialogFooter>
				<Button variant="cancel" onClick={() => dispatch("dialog.cancel")}>
					Cancel
				</Button>
				<Button variant="primary" onClick={handleSave}>
					Save
				</Button>
			</DialogFooter>

			<Show when={showConfigDialog() && selectedEngine()}>
				<EngineDialog
					mode="edit"
					engine={
						{
							...selectedEngine(),
							id: selectedDraftIndex() ?? 0,
						} as Engine
					}
					onSave={(data) => {
						void handleConfigSave(data);
					}}
					onClose={() => setShowConfigDialog(false)}
				/>
			</Show>
		</Modal>
	);
}
