import { createSignal, Show } from "solid-js";
import { extractError } from "../commands";
import { Button } from "./ui/Button";
import { DialogFooter } from "./ui/DialogFooter";
import { LabeledTextField } from "./ui/LabeledTextField";
import { Modal } from "./ui/Modal";
import { StatusMessage } from "./ui/StatusMessage";

interface NameInputDialogProps {
	title: string;
	submitLabel: string;
	submittingLabel: string;
	placeholder: string;
	path: string;
	onCreate: (name: string) => Promise<void>;
	onClose: () => void;
}

export function NameInputDialog(props: NameInputDialogProps) {
	const [name, setName] = createSignal("");
	const [creating, setCreating] = createSignal(false);
	const [error, setError] = createSignal<string | null>(null);

	const submit = async () => {
		const trimmed = name().trim();
		if (!trimmed || creating()) return;
		setCreating(true);
		setError(null);
		try {
			await props.onCreate(trimmed);
		} catch (e) {
			setError(extractError(e).message);
			setCreating(false);
		}
	};

	return (
		<Modal onClose={props.onClose} busy={creating()}>
			<div class="dialog__body">
				<h2 class="dialog__title">{props.title}</h2>
				<p class="dialog__path">Create in: {props.path}</p>
				<LabeledTextField
					label="Name"
					value={name()}
					onChange={setName}
					placeholder={props.placeholder}
					autofocus
					onEnter={submit}
					disabled={creating()}
				/>
				<Show when={error()}>
					<StatusMessage variant="danger" class="status-message--inline">
						{error()}
					</StatusMessage>
				</Show>
			</div>
			<DialogFooter>
				<Button variant="cancel" onClick={props.onClose} disabled={creating()}>
					Cancel
				</Button>
				<Button
					variant="primary"
					onClick={submit}
					disabled={creating() || !name().trim()}
				>
					{creating() ? props.submittingLabel : props.submitLabel}
				</Button>
			</DialogFooter>
		</Modal>
	);
}
