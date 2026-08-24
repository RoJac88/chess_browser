import {
	CloseButton as ToastCloseButton,
	Description as ToastDescription,
	Root as ToastRoot,
	Title as ToastTitle,
	toaster,
} from "@kobalte/core/toast";
import { CloseIcon } from "./components/icons";

type ToastKind = "error" | "info" | "success";

interface ToastOptions {
	/** Invoked when the toast body is clicked (e.g. open the Tasks tab). */
	onClick?: () => void;
}

function show(
	kind: ToastKind,
	title: string,
	message?: string,
	options?: ToastOptions,
) {
	toaster.show((tprops) => (
		<ToastRoot
			toastId={tprops.toastId}
			class={`toast toast--${kind}`}
			classList={{
				"toast--clickable": options?.onClick != null,
			}}
			onClick={options?.onClick}
		>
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

export function showError(
	title: string,
	message?: string,
	options?: ToastOptions,
) {
	show("error", title, message, options);
}

export function showInfo(
	title: string,
	message?: string,
	options?: ToastOptions,
) {
	show("info", title, message, options);
}

export function showSuccess(
	title: string,
	message?: string,
	options?: ToastOptions,
) {
	show("success", title, message, options);
}
