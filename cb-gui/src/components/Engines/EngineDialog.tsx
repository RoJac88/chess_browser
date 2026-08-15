import { Checkbox } from "@kobalte/core/checkbox";
import { TextField } from "@kobalte/core/text-field";
import { createMemo, createSignal, For, onMount, Show } from "solid-js";
import { engineHandshake, extractError } from "../../commands";
import type { AdvancedOptionValue, UciOption } from "../../types";
import { RefreshIcon } from "../icons";
import { Button } from "../ui/Button";
import { FormField } from "../ui/FormField";
import { IconButton } from "../ui/IconButton";
import { Modal } from "../ui/Modal";
import { NumberInput } from "../ui/NumberInput";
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
	const [threads, setThreads] = createSignal(initial.threads);
	const [hash, setHash] = createSignal(initial.hash);
	const [multiPv, setMultiPv] = createSignal(initial.multiPv);
	const [moveOverhead, setMoveOverhead] = createSignal(initial.moveOverhead);
	const [ponder, setPonder] = createSignal(initial.ponder);
	const [ownBook, setOwnBook] = createSignal(initial.ownBook);
	const [limitStrength, setLimitStrength] = createSignal(initial.limitStrength);
	const [handshake, setHandshake] = createSignal<HandshakeStatus>("idle");
	const [handshakeError, setHandshakeError] = createSignal("");
	const [identifiedName, setIdentifiedName] = createSignal("");
	const [detectedOptions, setDetectedOptions] = createSignal<UciOption[]>([]);
	const [showAdvanced, setShowAdvanced] = createSignal(false);
	const [advanced, setAdvanced] = createSignal<
		Record<string, AdvancedOptionValue>
	>(props.engine?.advanced ?? {});

	const advancedOptions = createMemo(() =>
		detectedOptions().filter(
			(option) =>
				option.type !== "button" && !COMMON_OPTION_NAMES.has(option.name),
		),
	);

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
				threads: threads(),
				hash: hash(),
				multiPv: multiPv(),
				moveOverhead: moveOverhead(),
				ponder: ponder(),
				ownBook: ownBook(),
				limitStrength: limitStrength(),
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
				<Checkbox
					class="engine-dialog__checkbox"
					checked={Boolean(current)}
					onChange={(checked) => setAdvancedValue(option.name, checked)}
				>
					<Checkbox.Input
						class="engine-dialog__checkbox-input"
						aria-label={option.name}
					/>
					<Checkbox.Control class="engine-dialog__checkbox-control">
						<Checkbox.Indicator class="engine-dialog__checkbox-indicator">
							✓
						</Checkbox.Indicator>
					</Checkbox.Control>
				</Checkbox>
			);
		}
		return (
			<TextField
				class="form-field"
				value={typeof current === "string" ? current : ""}
				onChange={(value) => setAdvancedValue(option.name, value)}
			>
				<TextField.Input class="text-input" aria-label={option.name} />
			</TextField>
		);
	};

	return (
		<Modal
			onClose={props.onClose}
			class="engine-dialog"
			ariaLabel={props.mode === "edit" ? "Configure engine" : "Add engine"}
		>
			<div class="dialog__body">
				<h2 class="dialog__title">
					{props.mode === "edit" ? "Configure engine" : "Add engine"}
				</h2>
				<p class="dialog__text">
					Point to a UCI-compatible executable to configure it.
				</p>

				<div class="engine-dialog__fields">
					<TextField class="form-field" value={name()} onChange={setName}>
						<TextField.Label class="form-field__label">
							Display name
						</TextField.Label>
						<TextField.Input
							class="text-input"
							placeholder="e.g. Stockfish 17"
							ref={(el: HTMLInputElement) => el?.focus()}
						/>
					</TextField>
					<TextField class="form-field" value={path()} onChange={setPath}>
						<TextField.Label class="form-field__label">
							Executable path
						</TextField.Label>
						<TextField.Input
							class="text-input"
							placeholder="/usr/bin/stockfish"
						/>
					</TextField>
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

				<div class="engine-dialog__section">
					<h3 class="engine-dialog__section-title">Common settings</h3>
					<p class="engine-dialog__section-description">
						Engine options sent over the UCI protocol.
					</p>
					<div class="engine-dialog__settings-grid">
						<FormField label="Threads">
							<NumberInput
								defaultValue={String(threads())}
								min={1}
								onInput={(value) => setThreads(Number(value))}
								ariaLabel="Threads"
							/>
						</FormField>
						<FormField label="Hash (MB)">
							<NumberInput
								defaultValue={String(hash())}
								min={1}
								onInput={(value) => setHash(Number(value))}
								ariaLabel="Hash in megabytes"
							/>
						</FormField>
						<FormField label="MultiPV (lines)">
							<NumberInput
								defaultValue={String(multiPv())}
								min={1}
								onInput={(value) => setMultiPv(Number(value))}
								ariaLabel="MultiPV lines"
							/>
						</FormField>
						<FormField label="Move overhead (ms)">
							<NumberInput
								defaultValue={String(moveOverhead())}
								min={0}
								onInput={(value) => setMoveOverhead(Number(value))}
								ariaLabel="Move overhead in milliseconds"
							/>
						</FormField>
					</div>
				</div>

				<div class="engine-dialog__section">
					<h3 class="engine-dialog__section-title">Options</h3>
					<div class="engine-dialog__checkboxes">
						<Checkbox
							class="engine-dialog__checkbox"
							checked={ponder()}
							onChange={setPonder}
						>
							<Checkbox.Input class="engine-dialog__checkbox-input" />
							<Checkbox.Control class="engine-dialog__checkbox-control">
								<Checkbox.Indicator class="engine-dialog__checkbox-indicator">
									✓
								</Checkbox.Indicator>
							</Checkbox.Control>
							<Checkbox.Label class="engine-dialog__checkbox-label">
								Ponder
							</Checkbox.Label>
						</Checkbox>
						<Checkbox
							class="engine-dialog__checkbox"
							checked={ownBook()}
							onChange={setOwnBook}
						>
							<Checkbox.Input class="engine-dialog__checkbox-input" />
							<Checkbox.Control class="engine-dialog__checkbox-control">
								<Checkbox.Indicator class="engine-dialog__checkbox-indicator">
									✓
								</Checkbox.Indicator>
							</Checkbox.Control>
							<Checkbox.Label class="engine-dialog__checkbox-label">
								Own book
							</Checkbox.Label>
						</Checkbox>
						<Checkbox
							class="engine-dialog__checkbox"
							checked={limitStrength()}
							onChange={setLimitStrength}
						>
							<Checkbox.Input class="engine-dialog__checkbox-input" />
							<Checkbox.Control class="engine-dialog__checkbox-control">
								<Checkbox.Indicator class="engine-dialog__checkbox-indicator">
									✓
								</Checkbox.Indicator>
							</Checkbox.Control>
							<Checkbox.Label class="engine-dialog__checkbox-label">
								Limit strength
							</Checkbox.Label>
						</Checkbox>
					</div>
				</div>

				<div class="engine-dialog__section">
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
										Run a successful handshake to load the engine options.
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
				</div>
			</div>
			<div class="dialog__footer">
				<Button variant="cancel" onClick={props.onClose}>
					Cancel
				</Button>
				<Button variant="primary" onClick={save} disabled={!canSave()}>
					Save
				</Button>
			</div>
		</Modal>
	);
}
