import type { JSX } from "solid-js";
import { Show } from "solid-js";
import { useAction } from "../../actions";
import { Button } from "./Button";
import { Modal } from "./Modal";
import { StatusMessage } from "./StatusMessage";

interface ConfirmDialogProps {
	title: string;
	message?: JSX.Element;
	confirmLabel: string;
	secondaryLabel?: string;
	busy?: boolean;
	busyTitle?: string;
	busyMessage?: JSX.Element;
	danger?: boolean;
	error?: string | null;
	registerActions?: boolean;
	children?: JSX.Element;
	onConfirm: () => void;
	onSecondary?: () => void;
	onCancel: () => void;
}

export function ConfirmDialog(props: ConfirmDialogProps) {
	const registerActions = () => props.registerActions !== false;

	if (registerActions()) {
		useAction({
			id: "dialog.confirm",
			when: () => !props.busy,
			run: props.onConfirm,
		});
		useAction({
			id: "dialog.cancel",
			when: () => !props.busy,
			run: props.onCancel,
		});
	}

	return (
		<Modal
			size="sm"
			title={props.busy ? (props.busyTitle ?? props.title) : props.title}
			onClose={() => props.onCancel()}
			busy={props.busy}
			footer={
				<Show when={!props.busy}>
					{/* Cancel takes initial focus: Enter on open never confirms. */}
					<Button
						variant="cancel"
						data-autofocus=""
						onClick={() => props.onCancel()}
					>
						Cancel
					</Button>
					<Show when={props.secondaryLabel && props.onSecondary}>
						<Button onClick={() => props.onSecondary?.()}>
							{props.secondaryLabel}
						</Button>
					</Show>
					<Button
						variant={props.danger ? "danger" : "primary"}
						onClick={() => props.onConfirm()}
					>
						{props.confirmLabel}
					</Button>
				</Show>
			}
		>
			<div class="dialog__body">
				<Show
					when={!props.busy}
					fallback={
						<div class="dialog__busy">
							<Show when={props.busyMessage}>
								<p class="dialog__text">{props.busyMessage}</p>
							</Show>
							<div class="spinner" />
						</div>
					}
				>
					<Show when={props.message}>
						<p class="dialog__text">{props.message}</p>
					</Show>
					<Show when={props.error}>
						<StatusMessage variant="danger" class="status-message--inline">
							{props.error}
						</StatusMessage>
					</Show>
					{props.children}
				</Show>
			</div>
		</Modal>
	);
}
