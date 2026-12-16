import { createSignal, Show } from "solid-js";
import { useAction, useDispatch } from "../actions";
import { extractError } from "../commands";
import { Button } from "./ui/Button";
import { LabeledTextField } from "./ui/LabeledTextField";
import { Modal } from "./ui/Modal";
import { StatusMessage } from "./ui/StatusMessage";

interface NameInputDialogProps {
	title: string;
	submitLabel: string;
	submittingLabel: string;
	placeholder: string;
	path?: string;
	initialValue?: string;
	onCreate: (name: string) => Promise<void>;
	onClose: () => void;
}

export function NameInputDialog(props: NameInputDialogProps) {
	const dispatch = useDispatch();
	const [name, setName] = createSignal(props.initialValue ?? "");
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
	useAction({ id: "name-dialog.submit", run: () => void submit() });
	useAction({ id: "dialog.cancel", run: props.onClose });

	return (
		<Modal
			size="sm"
			title={props.title}
			subtitle={
				props.path ? (
					<span class="dialog__path">In {props.path}</span>
				) : undefined
			}
			onClose={() => props.onClose()}
			busy={creating()}
			footer={
				<>
					<Button
						variant="cancel"
						onClick={() => props.onClose()}
						disabled={creating()}
					>
						Cancel
					</Button>
					<Button
						variant="primary"
						onClick={() => dispatch("name-dialog.submit")}
						disabled={creating() || !name().trim()}
					>
						{creating() ? props.submittingLabel : props.submitLabel}
					</Button>
				</>
			}
		>
			<div class="dialog__body">
				<LabeledTextField
					label="Name"
					value={name()}
					onChange={setName}
					placeholder={props.placeholder}
					autofocus
					onEnter={() => dispatch("name-dialog.submit")}
					disabled={creating()}
				/>
				<Show when={error()}>
					<StatusMessage variant="danger" class="status-message--inline">
						{error()}
					</StatusMessage>
				</Show>
			</div>
		</Modal>
	);
}
