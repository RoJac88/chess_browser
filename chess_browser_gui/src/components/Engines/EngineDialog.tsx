import { createMemo, createSignal, For, onMount, Show } from "solid-js";
import type { AdvancedOptionValue, UciOption } from "../../commands";
import { engineHandshake, extractError } from "../../commands";
import { loadLastOpenedDir } from "../../utils";
import { FilePickerDialog } from "../FilePickerDialog";
import { RefreshIcon } from "../icons";
import { Button } from "../ui/Button";
import { CheckboxRow } from "../ui/CheckboxRow";
import { DialogFooter } from "../ui/DialogFooter";
import { DialogHeader } from "../ui/DialogHeader";
import { FormField } from "../ui/FormField";
import { IconButton } from "../ui/IconButton";
import { LabeledTextField } from "../ui/LabeledTextField";
import { Modal } from "../ui/Modal";
import { NumberInput } from "../ui/NumberInput";
import { Section } from "../ui/Section";
import { SelectField } from "../ui/SelectField";
import { StatusMessage } from "../ui/StatusMessage";
import { DEFAULT_ENGINE_SETTINGS, type Engine } from "./types";
import "./EngineDialog.css";

type HandshakeStatus = "idle" | "checking" | "success" | "error";

const COMMON_OPTION_NAMES = new Set([
	"Threads",
	"Hash",
	"MultiPV",
	"Move Overhead",
	"Ponder",
	"OwnBook",
	"UCI_LimitStrength",
]);

interface EngineDialogProps {
	mode: "add" | "edit";
	engine?: Engine;
	onSave: (data: Omit<Engine, "id">) => void;
	onClose: () => void;
}

export function EngineDialog(props: EngineDialogProps) {
	const initial = props.engine?.settings ?? DEFAULT_ENGINE_SETTINGS;

	const [name, setName] = createSignal(props.engine?.name ?? "");
	const [path, setPath] = createSignal(props.engine?.path ?? "");
	const [threads, setThreads] = createSignal<number | null>(initial.threads);
	const [hash, setHash] = createSignal<number | null>(initial.hash);
	const [multiPv, setMultiPv] = createSignal<number | null>(initial.multiPv);
	const [moveOverhead, setMoveOverhead] = createSignal<number | null>(
		initial.moveOverhead,
	);
	const [ponder, setPonder] = createSignal<boolean | null>(initial.ponder);
	const [ownBook, setOwnBook] = createSignal<boolean | null>(initial.ownBook);
	const [limitStrength, setLimitStrength] = createSignal<boolean | null>(
		initial.limitStrength,
	);
	const [handshake, setHandshake] = createSignal<HandshakeStatus>("idle");
	const [handshakeError, setHandshakeError] = createSignal("");
	const [identifiedName, setIdentifiedName] = createSignal("");
	const [detectedOptions, setDetectedOptions] = createSignal<UciOption[]>([]);
	const [showAdvanced, setShowAdvanced] = createSignal(false);
	const [pickerOpen, setPickerOpen] = createSignal(false);
	const [advanced, setAdvanced] = createSignal<
		Record<string, AdvancedOptionValue>
	>(props.engine?.advanced ?? {});

	const advancedOptions = createMemo(() =>
		detectedOptions().filter(
			(option) =>
				option.type !== "button" && !COMMON_OPTION_NAMES.has(option.name),
		),
	);

	const commonOption = (name: string) =>
		detectedOptions().find((option) => option.name === name);
	const commonOptionUnavailable = (name: string) =>
		handshake() === "success" && commonOption(name) == null;

	const optionNumberDefault = (name: string): number | null => {
		const value = commonOption(name)?.default;
		return typeof value === "number" ? value : null;
	};
	const optionBooleanDefault = (name: string): boolean | null => {
		const value = commonOption(name)?.default;
		return typeof value === "boolean" ? value : null;
	};

	const applyHandshakeDefaults = () => {
		setThreads(
			commonOption("Threads")
				? props.engine
					? initial.threads
					: optionNumberDefault("Threads")
				: null,
		);
		setHash(
			commonOption("Hash")
				? props.engine
					? initial.hash
					: optionNumberDefault("Hash")
				: null,
		);
		setMultiPv(
			commonOption("MultiPV")
				? props.engine
					? initial.multiPv
					: optionNumberDefault("MultiPV")
				: null,
		);
		setMoveOverhead(
			commonOption("Move Overhead")
				? props.engine
					? initial.moveOverhead
					: optionNumberDefault("Move Overhead")
				: null,
		);
		setPonder(
			commonOption("Ponder")
				? props.engine
					? initial.ponder
					: optionBooleanDefault("Ponder")
				: null,
		);
		setOwnBook(
			commonOption("OwnBook")
				? props.engine
					? initial.ownBook
					: optionBooleanDefault("OwnBook")
				: null,
		);
		setLimitStrength(
			commonOption("UCI_LimitStrength")
				? props.engine
					? initial.limitStrength
					: optionBooleanDefault("UCI_LimitStrength")
				: null,
		);
	};

	const advancedOverrideCount = createMemo(() => {
		let count = 0;
		for (const option of detectedOptions()) {
			const current = advanced()[option.name] ?? option.default;
			if (current !== null && option.default !== current) count++;
		}
		return count;
	});

	const currentValue = (option: UciOption): AdvancedOptionValue | null =>
		advanced()[option.name] ?? option.default;

	const setAdvancedValue = (optionName: string, value: AdvancedOptionValue) => {
		setAdvanced((prev) => ({ ...prev, [optionName]: value }));
	};

	const canSave = () => name().trim() !== "" && path().trim() !== "";

	const retryHandshake = async () => {
		const executable = path().trim();
		if (executable === "" || handshake() === "checking") return;
		setHandshake("checking");
		setHandshakeError("");
		try {
			const result = await engineHandshake(executable);
			setIdentifiedName(result.name);
			setDetectedOptions(result.options);
			setHandshake("success");
			applyHandshakeDefaults();
		} catch (e) {
			setHandshakeError(extractError(e).message);
			setHandshake("error");
		}
	};

	onMount(() => {
		if (props.engine?.path) {
			retryHandshake();
		}
	});

	const buildAdvancedOverrides = (): Record<string, AdvancedOptionValue> => {
		if (handshake() !== "success") return { ...advanced() };
		const overrides: Record<string, AdvancedOptionValue> = {};
		for (const option of detectedOptions()) {
			const current = advanced()[option.name] ?? option.default;
			if (current !== null && option.default !== current) {
				overrides[option.name] = current;
			}
		}
		return overrides;
	};

	const save = () => {
		props.onSave({
			name: name().trim(),
			path: path().trim(),
			settings: {
				threads: threads() ?? initial.threads,
				hash: hash() ?? initial.hash,
				multiPv: multiPv() ?? initial.multiPv,
				moveOverhead: moveOverhead() ?? initial.moveOverhead,
				ponder: ponder() ?? initial.ponder,
				ownBook: ownBook() ?? initial.ownBook,
				limitStrength: limitStrength() ?? initial.limitStrength,
			},
			advanced: buildAdvancedOverrides(),
		});
		props.onClose();
	};

	const renderAdvancedControl = (option: UciOption) => {
		const current = currentValue(option);
		if (option.type === "spin") {
			return (
				<NumberInput
					defaultValue={current == null ? "" : String(current)}
					min={option.min ?? undefined}
					max={option.max ?? undefined}
					onInput={(value) => setAdvancedValue(option.name, Number(value))}
					ariaLabel={`${option.name} value`}
				/>
			);
		}
		if (option.type === "combo") {
			return (
				<SelectField<string>
					options={option.vars ?? []}
					optionValue={(opt) => opt}
					optionLabel={(opt) => opt}
					value={typeof current === "string" ? current : null}
					onChange={(value) => {
						if (value != null) setAdvancedValue(option.name, value);
					}}
					ariaLabel={`${option.name} value`}
				/>
			);
		}
		if (option.type === "check") {
			return (
				<CheckboxRow
					checked={Boolean(current)}
					onChange={(checked) => setAdvancedValue(option.name, checked)}
					ariaLabel={option.name}
				/>
			);
		}
		return (
			<LabeledTextField
				ariaLabel={option.name}
				value={typeof current === "string" ? current : ""}
				onChange={(value) => setAdvancedValue(option.name, value)}
			/>
		);
	};

	return (
		<Modal
			onClose={props.onClose}
			class="engine-dialog"
			ariaLabel={props.mode === "edit" ? "Configure engine" : "Add engine"}
		>
			<DialogHeader
				title={props.mode === "edit" ? "Configure engine" : "Add engine"}
				subtitle="Point to a UCI-compatible executable to configure it."
			/>
			<div class="dialog__body">
				<div class="engine-dialog__fields">
					<LabeledTextField
						label="Display name"
						value={name()}
						onChange={setName}
						placeholder="e.g. Stockfish 17"
						autofocus
					/>
					<div class="form-field">
						<span class="form-field__label">Executable path</span>
						<div class="engine-dialog__path-row">
							<button
								type="button"
								class="engine-dialog__path-input"
								title={path() || "Click Browse to locate engine"}
								aria-label="Executable path, click to browse"
								onClick={() => setPickerOpen(true)}
							>
								<Show
									when={path()}
									fallback={
										<span class="engine-dialog__path-placeholder">
											Not set — click Browse to locate engine
										</span>
									}
								>
									{(p) => (
										<span class="engine-dialog__path-text" title={p()}>
											{p()}
										</span>
									)}
								</Show>
							</button>
							<Button onClick={() => setPickerOpen(true)}>Browse…</Button>
						</div>
					</div>
				</div>

				<div class="engine-dialog__status">
					<div class="engine-dialog__status-message">
						<Show when={handshake() === "success"}>
							<div data-options-count={detectedOptions().length}>
								<StatusMessage variant="success" class="status-message--inline">
									Handshake ok - identified as {identifiedName()}
								</StatusMessage>
							</div>
						</Show>
						<Show when={handshake() === "error"}>
							<StatusMessage variant="danger" class="status-message--inline">
								{handshakeError() ||
									'Handshake failed - the engine did not respond to "uci".'}
							</StatusMessage>
						</Show>
						<Show when={handshake() === "checking"}>
							<StatusMessage variant="info" class="status-message--inline">
								Contacting engine...
							</StatusMessage>
						</Show>
						<Show when={handshake() === "idle"}>
							<span class="engine-dialog__status-placeholder">
								Not connected
							</span>
						</Show>
					</div>
					<IconButton
						class="engine-dialog__retry"
						classList={{
							"engine-dialog__retry--spinning": handshake() === "checking",
						}}
						title="Retry engine handshake"
						aria-label="Retry engine handshake"
						disabled={handshake() === "checking"}
						onClick={retryHandshake}
					>
						<RefreshIcon size={14} />
					</IconButton>
				</div>

				<Section
					class="section--stacked"
					title="Common settings"
					description="Engine options sent over the UCI protocol."
				>
					<div class="engine-dialog__settings-grid">
						<FormField label="Threads">
							<NumberInput
								defaultValue={threads() == null ? "" : String(threads())}
								value={threads() == null ? "" : String(threads())}
								min={1}
								disabled={commonOptionUnavailable("Threads")}
								onInput={(value) =>
									setThreads(value === "" ? null : Number(value))
								}
								ariaLabel="Threads"
							/>
						</FormField>
						<FormField label="Hash (MB)">
							<NumberInput
								defaultValue={hash() == null ? "" : String(hash())}
								value={hash() == null ? "" : String(hash())}
								min={1}
								disabled={commonOptionUnavailable("Hash")}
								onInput={(value) =>
									setHash(value === "" ? null : Number(value))
								}
								ariaLabel="Hash in megabytes"
							/>
						</FormField>
						<FormField label="MultiPV (lines)">
							<NumberInput
								defaultValue={multiPv() == null ? "" : String(multiPv())}
								value={multiPv() == null ? "" : String(multiPv())}
								min={1}
								disabled={commonOptionUnavailable("MultiPV")}
								onInput={(value) =>
									setMultiPv(value === "" ? null : Number(value))
								}
								ariaLabel="MultiPV lines"
							/>
						</FormField>
						<FormField label="Move overhead (ms)">
							<NumberInput
								defaultValue={
									moveOverhead() == null ? "" : String(moveOverhead())
								}
								value={moveOverhead() == null ? "" : String(moveOverhead())}
								min={0}
								disabled={commonOptionUnavailable("Move Overhead")}
								onInput={(value) =>
									setMoveOverhead(value === "" ? null : Number(value))
								}
								ariaLabel="Move overhead in milliseconds"
							/>
						</FormField>
					</div>
				</Section>

				<Section class="section--stacked" title="Options">
					<div class="checkbox-list checkbox-list--inline">
						<CheckboxRow
							checked={ponder() ?? false}
							disabled={commonOptionUnavailable("Ponder")}
							onChange={setPonder}
							label="Ponder"
						/>
						<CheckboxRow
							checked={ownBook() ?? false}
							disabled={commonOptionUnavailable("OwnBook")}
							onChange={setOwnBook}
							label="Own book"
						/>
						<CheckboxRow
							checked={limitStrength() ?? false}
							disabled={commonOptionUnavailable("UCI_LimitStrength")}
							onChange={setLimitStrength}
							label="Limit strength"
						/>
					</div>
				</Section>

				<Section class="section--stacked">
					<Button
						variant="default"
						class="engine-dialog__advanced-toggle"
						aria-expanded={showAdvanced()}
						onClick={() => setShowAdvanced((visible) => !visible)}
					>
						<span
							class="engine-dialog__advanced-chevron"
							classList={{ "is-open": showAdvanced() }}
						>
							▸
						</span>
						<span>Advanced settings</span>
						<Show when={advancedOverrideCount() > 0}>
							<span class="engine-dialog__advanced-count">
								{advancedOverrideCount()}
							</span>
						</Show>
					</Button>
					<Show when={showAdvanced()}>
						<div class="engine-dialog__advanced-section">
							<Show
								when={handshake() === "success" && advancedOptions().length > 0}
								fallback={
									<p class="engine-dialog__advanced-empty">
										{handshake() === "success"
											? "This engine does not provide any additional options."
											: "Run a successful handshake to load the engine options."}
									</p>
								}
							>
								<div class="engine-dialog__advanced-list">
									<For each={advancedOptions()}>
										{(option) => (
											<div class="engine-dialog__advanced-row">
												<span
													class="engine-dialog__advanced-name"
													title={option.name}
												>
													{option.name}
												</span>
												<div class="engine-dialog__advanced-control">
													{renderAdvancedControl(option)}
												</div>
											</div>
										)}
									</For>
								</div>
							</Show>
						</div>
					</Show>
				</Section>
			</div>
			<DialogFooter>
				<Button variant="cancel" onClick={props.onClose}>
					Cancel
				</Button>
				<Button variant="primary" onClick={save} disabled={!canSave()}>
					Save
				</Button>
			</DialogFooter>
			<Show when={pickerOpen()}>
				<FilePickerDialog
					mode="executable"
					initialPath={path() || null}
					fallbackPath={loadLastOpenedDir()}
					onSelect={(selected) => {
						setPickerOpen(false);
						setPath(selected);
						// Trigger handshake after picking executable
						queueMicrotask(() => void retryHandshake());
					}}
					onClose={() => setPickerOpen(false)}
				/>
			</Show>
		</Modal>
	);
}
