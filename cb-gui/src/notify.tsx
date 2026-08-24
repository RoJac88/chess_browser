import {
	CloseButton as ToastCloseButton,
	Description as ToastDescription,
	Root as ToastRoot,
	Title as ToastTitle,
	toaster,
} from "@kobalte/core/toast";
import { CloseIcon } from "./components/icons";

type ToastKind = "error" | "info" | "success";

function show(kind: ToastKind, title: string, message?: string) {
	toaster.show((tprops) => (
		<ToastRoot toastId={tprops.toastId} class={`toast toast--${kind}`}>
			<div class="toast__body">
				<ToastTitle class="toast__title">{title}</ToastTitle>
				{message ? (
					<ToastDescription class="toast__description">
						{message}
					</ToastDescription>
				) : null}
			</div>
			<ToastCloseButton
				class="icon-button icon-button--sm"
				aria-label="Dismiss"
			>
				<CloseIcon size={12} />
			</ToastCloseButton>
		</ToastRoot>
	));
}

export function showError(title: string, message?: string) {
	show("error", title, message);
}

export function showInfo(title: string, message?: string) {
	show("info", title, message);
}

export function showSuccess(title: string, message?: string) {
	show("success", title, message);
}
