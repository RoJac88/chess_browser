import type { JSX } from "solid-js";
import { Show, splitProps } from "solid-js";
import { Button } from "./Button";
import "./StatusMessage.css";

export type StatusMessageVariant = "info" | "success" | "warning" | "danger";

export interface StatusMessageProps {
	variant?: StatusMessageVariant;
	title?: JSX.Element;
	onDismiss?: () => void;
	dismissLabel?: string;
	role?: "alert" | "status";
	class?: string;
	children?: JSX.Element;
	actions?: JSX.Element;
}

export function StatusMessage(props: StatusMessageProps) {
	const [local, others] = splitProps(props, [
		"variant",
		"title",
		"onDismiss",
		"dismissLabel",
		"role",
		"class",
		"children",
		"actions",
	]);

	const variant = () => local.variant ?? "info";

	return (
		<div
			{...others}
			class={local.class ? `status-message ${local.class}` : "status-message"}
			classList={{ [`status-message--${variant()}`]: true }}
			role={
				local.role ??
				(variant() === "danger" || variant() === "warning" ? "alert" : "status")
			}
		>
			<div class="status-message__body">
				<Show when={local.title}>
					<div class="status-message__title">{local.title}</div>
				</Show>
				<div class="status-message__text">{local.children}</div>
			</div>
			<Show when={local.actions || local.onDismiss}>
				<div class="status-message__actions">
					<Show when={local.actions}>{local.actions}</Show>
					<Show when={local.onDismiss}>
						<Button
							variant="ghost"
							size="sm"
							class="status-message__dismiss"
							type="button"
							onClick={local.onDismiss}
						>
							{local.dismissLabel ?? "Dismiss"}
						</Button>
					</Show>
				</div>
			</Show>
		</div>
	);
}
