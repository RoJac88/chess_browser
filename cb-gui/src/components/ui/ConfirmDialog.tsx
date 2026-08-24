import type { JSX } from "solid-js";
import { Show } from "solid-js";
import { useAction, useDispatch } from "../../actions";
import { Button } from "./Button";
import { DialogFooter } from "./DialogFooter";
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
	const dispatch = useDispatch();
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
			onClose={() => dispatch("dialog.cancel")}
			busy={props.busy}
			closeOnEscape={false}
		>
			<Show when={props.busy}>
				<div class="dialog__body">
					<h2 class="dialog__title">{props.busyTitle ?? props.title}</h2>
					<Show when={props.busyMessage}>
						<p class="dialog__text">{props.busyMessage}</p>
					</Show>
					<div class="spinner" />
				</div>
			</Show>
			<Show when={!props.busy}>
				<div class="dialog__body">
					<h2 class="dialog__title">{props.title}</h2>
					<Show when={props.message}>
						<p class="dialog__text">{props.message}</p>
					</Show>
					<Show when={props.error}>
						<StatusMessage variant="danger" class="status-message--inline">
							{props.error}
						</StatusMessage>
					</Show>
					{props.children}
				</div>
				<DialogFooter>
					<Button variant="cancel" onClick={() => dispatch("dialog.cancel")}>
						Cancel
					</Button>
					<Show when={props.secondaryLabel && props.onSecondary}>
						<Button
							variant="primary"
							onClick={() => dispatch("dialog.discard")}
						>
							{props.secondaryLabel}
						</Button>
					</Show>
					<Button
						variant={props.danger ? "danger" : "primary"}
						onClick={() => dispatch("dialog.confirm")}
					>
						{props.confirmLabel}
					</Button>
				</DialogFooter>
			</Show>
		</Modal>
	);
}
