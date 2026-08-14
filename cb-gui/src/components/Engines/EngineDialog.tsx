import { Checkbox } from "@kobalte/core/checkbox";
import { TextField } from "@kobalte/core/text-field";
import { createSignal, onMount, Show } from "solid-js";
import { engineHandshake, extractError } from "../../commands";
import type { UciOption } from "../../types";
import { RefreshIcon } from "../icons";
import { Button } from "../ui/Button";
import { FormField } from "../ui/FormField";
import { Modal } from "../ui/Modal";
import { NumberInput } from "../ui/NumberInput";
import { StatusMessage } from "../ui/StatusMessage";
import { DEFAULT_ENGINE_SETTINGS, type Engine } from "./types";
import "./EngineDialog.css";

type HandshakeStatus = "idle" | "checking" | "success" | "error";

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
		});
		props.onClose();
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
					<button
						type="button"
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
					</button>
				</div>

				<div class="engine-dialog__section">
					<h3 class="engine-dialog__section-title">Common settings</h3>
					<p class="engine-dialog__section-description">
						Engine options sent over the UCI protocol.
					</p>
					<div class="engine-dialog__settings-grid">
						<FormField label="Threads">
							<NumberInput
								defaultValue={threads()}
								min={1}
								onInput={setThreads}
								ariaLabel="Threads"
							/>
						</FormField>
						<FormField label="Hash (MB)">
							<NumberInput
								defaultValue={hash()}
								min={1}
								onInput={setHash}
								ariaLabel="Hash in megabytes"
							/>
						</FormField>
						<FormField label="MultiPV (lines)">
							<NumberInput
								defaultValue={multiPv()}
								min={1}
								onInput={setMultiPv}
								ariaLabel="MultiPV lines"
							/>
						</FormField>
						<FormField label="Move overhead (ms)">
							<NumberInput
								defaultValue={moveOverhead()}
								min={0}
								onInput={setMoveOverhead}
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
