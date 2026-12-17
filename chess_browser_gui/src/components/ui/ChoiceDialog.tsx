import type { JSX } from "solid-js";
import { For, Show } from "solid-js";
import type { ButtonVariant } from "./Button";
import { Button } from "./Button";
import { Modal } from "./Modal";
import "./ChoiceDialog.css";

export interface ChoiceDialogOption {
	label: JSX.Element;
	onSelect: () => void;
	variant?: ButtonVariant;
	disabled?: boolean;
	title?: string;
	class?: string;
}

interface ChoiceDialogProps {
	title: JSX.Element;
	/** One line under the title (e.g. the move or game it is about). */
	subtitle?: JSX.Element;
	description?: JSX.Element;
	options: ChoiceDialogOption[];
	onClose: () => void;
	children?: JSX.Element;
	busy?: boolean;
	busyTitle?: JSX.Element;
	busyMessage?: JSX.Element;
	wide?: boolean;
	class?: string;
}

export function ChoiceDialog(props: ChoiceDialogProps) {
	return (
		<Modal
			onClose={props.onClose}
			busy={props.busy}
			size={props.wide ? "lg" : "md"}
			class={`choice-dialog ${props.class ?? ""}`.trim()}
			title={props.busy ? (props.busyTitle ?? props.title) : props.title}
			subtitle={props.busy ? undefined : props.subtitle}
			footer={
				<Show when={!props.busy}>
					<Button variant="cancel" onClick={props.onClose}>
						Cancel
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
					<Show when={props.description}>
						<p class="dialog__text">{props.description}</p>
					</Show>
					{props.children}
					<div class="choice-dialog__options">
						<For each={props.options}>
							{(option) => (
								<Button
									variant={option.variant ?? "default"}
									class={`choice-dialog__option ${option.class ?? ""}`.trim()}
									disabled={option.disabled}
									title={option.title}
									onClick={option.onSelect}
								>
									{option.label}
								</Button>
							)}
						</For>
					</div>
				</Show>
			</div>
		</Modal>
	);
}
