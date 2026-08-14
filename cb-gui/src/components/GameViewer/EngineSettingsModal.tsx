import { CloseButton } from "@kobalte/core/dialog";
import { createMemo, createSignal, Show } from "solid-js";
import { getConfig, saveConfig } from "../../commands";
import { showError } from "../../notify";
import type { EngineConfig } from "../../types";
import { WRITE_EVAL_POLICIES } from "../../types";
import { EngineDialog } from "../Engines/EngineDialog";
import type { Engine } from "../Engines/types";
import { CloseIcon, GearIcon } from "../icons";
import { Button } from "../ui/Button";
import { Modal } from "../ui/Modal";
import { NumberInput } from "../ui/NumberInput";
import { SelectField } from "../ui/SelectField";
import "./EngineSettingsModal.css";

const DEFAULT_MAX_DEPTH = 18;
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
	engines: EngineConfig[];
	selectedIndex: number | null;
	maxDepth: number;
	stopAtMaxDepth: boolean;
	writeEvalPolicy: string | null;
	lines: number;
	onSave: (payload: EngineSettingsPayload) => void;
	onEngineConfigSaved: (engine: EngineConfig, index: number) => void;
	onClose: () => void;
}

function parseMaxDepth(raw: string): number {
	const parsed = Number.parseInt(raw, 10);
	return Number.isNaN(parsed) || parsed < 1 ? DEFAULT_MAX_DEPTH : parsed;
}

function parseLines(raw: string): number {
	const parsed = Number.parseInt(raw, 10);
	return Number.isNaN(parsed)
		? DEFAULT_LINES
		: Math.max(1, Math.min(MAX_LINES, parsed));
}

export function EngineSettingsModal(props: EngineSettingsModalProps) {
	const [showConfigDialog, setShowConfigDialog] = createSignal(false);

	const [selectedDraftIndex, setSelectedDraftIndex] = createSignal(
		props.selectedIndex,
	);
	const [maxDepthText, setMaxDepthText] = createSignal(String(props.maxDepth));
	const [stopAtMaxDepthDraft, setStopAtMaxDepthDraft] = createSignal(
		props.stopAtMaxDepth,
	);
	const [writeEvalPolicyDraft, setWriteEvalPolicyDraft] = createSignal(
		props.writeEvalPolicy,
	);
	const [linesText, setLinesText] = createSignal(String(props.lines));

	const engineOptions = createMemo(() =>
		props.engines.map((engine, index) => ({ engine, index })),
	);

	const selectedEngine = createMemo(() => {
		const index = selectedDraftIndex();
		if (index == null) return null;
		return props.engines[index] ?? null;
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
		try {
			const cfg = await getConfig();
			const engines = cfg.engines ?? [];
			const next = engines.map((engine, i) => (i === index ? data : engine));
			await saveConfig({ ...cfg, engines: next });
			props.onEngineConfigSaved(data, index);
		} catch (err) {
			showError(
				"Failed to save engine config",
				err instanceof Error ? err.message : String(err),
			);
		}
	};

	return (
		<Modal
			onClose={props.onClose}
			class="engine-settings-modal"
			ariaLabel="Engine settings"
		>
			<div class="settings-modal__header">
				<h2 class="dialog__title">Engine settings</h2>
				<CloseButton class="settings-modal__close" type="button" title="Close">
					<CloseIcon size={14} />
				</CloseButton>
			</div>

			<div class="dialog__body">
				<div class="settings-modal__section">
					<h3 class="settings-modal__section-title">Engine</h3>
					<p class="settings-modal__section-description">
						Choose which engine this window loads.
					</p>
					<div class="settings-modal__field">
						<label class="settings-modal__label">Loaded engine</label>
						<div class="settings-modal__field-row">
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
							<Button
								onClick={() => setShowConfigDialog(true)}
								disabled={!selectedEngine()}
								title="Configure the loaded engine"
							>
								<div class="settings-modal__config-inner">
									<GearIcon size={14} />
									Config
								</div>
							</Button>
						</div>
					</div>
					<p class="engine-settings-modal__tip">
						Engine configuration is shared with the settings page and saved
						globally.
					</p>
				</div>

				<div class="settings-modal__section">
					<h3 class="settings-modal__section-title">Analysis</h3>
					<p class="settings-modal__section-description">
						Analysis behavior for this window only.
					</p>

					<div class="settings-modal__field">
						<label class="settings-modal__label">Max depth</label>
						<div class="settings-modal__field-row">
							<NumberInput
								defaultValue={maxDepthText()}
								min={1}
								onInput={setMaxDepthText}
								ariaLabel="Max depth"
							/>
						</div>
					</div>

					<div class="settings-modal__field">
						<label class="settings-modal__label">Stop at max depth</label>
						<div class="settings-modal__field-row">
							<label class="engine-settings-modal__checkbox-row">
								<input
									type="checkbox"
									checked={stopAtMaxDepthDraft()}
									onChange={(event) =>
										setStopAtMaxDepthDraft(event.currentTarget.checked)
									}
								/>
								Stop analyzing once the max depth is reached
							</label>
						</div>
					</div>

					<div class="settings-modal__field">
						<label class="settings-modal__label">Lines</label>
						<div class="settings-modal__field-row">
							<NumberInput
								defaultValue={linesText()}
								min={1}
								max={MAX_LINES}
								onInput={setLinesText}
								ariaLabel="Number of lines"
							/>
						</div>
					</div>
					<p class="engine-settings-modal__tip">
						Number of lines to show. Overrides the MultiPV value of the loaded
						engine.
					</p>
				</div>

				<div class="settings-modal__section">
					<h3 class="settings-modal__section-title">Eval comments</h3>
					<p class="settings-modal__section-description">
						How evaluations are written to the move comments.
					</p>
					<div class="settings-modal__field">
						<label class="settings-modal__label">Write eval policy</label>
						<div class="settings-modal__field-row">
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
						</div>
					</div>
				</div>
			</div>

			<div class="dialog__footer">
				<Button variant="cancel" onClick={props.onClose}>
					Cancel
				</Button>
				<Button variant="primary" onClick={handleSave}>
					Save
				</Button>
			</div>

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
