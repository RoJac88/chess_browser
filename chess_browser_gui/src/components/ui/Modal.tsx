import { Content, Overlay, Portal, Root } from "@kobalte/core/dialog";
import type { JSX } from "solid-js";
import { Show } from "solid-js";
import { DialogFooter } from "./DialogFooter";
import { DialogHeader } from "./DialogHeader";

export type ModalSize = "sm" | "md" | "lg" | "xl";

interface ModalProps {
	onClose: () => void;
	busy?: boolean;
	closeOnEscape?: boolean;
	/** Only needed without `title`; a title names the dialog itself. */
	ariaLabel?: string;
	/** Fixed width: sm 400, md 520 (default), lg 680, xl 880 px. */
	size?: ModalSize;
	class?: string;
	/** Header title. Every dialog should have one. */
	title?: JSX.Element;
	/** One line under the title saying what the dialog is for. */
	subtitle?: JSX.Element;
	/** Shown left of the title (e.g. a file-type icon). */
	icon?: JSX.Element;
	/** Extra header content, under the title and subtitle. */
	headerContent?: JSX.Element;
	/** Header close button; default true. */
	closeButton?: boolean;
	/** Footer actions, right-aligned, primary last. */
	footer?: JSX.Element;
	/** Body content. Wrap it in `.dialog__body` unless it lays itself out
	 * (tabs, split panes). */
	children?: JSX.Element;
}

/** Inside a dialog, opt-in autofocus targets: `data-autofocus` (set by
 * TextInput/LabeledTextField, or by hand on a button) or the native
 * `autofocus` attribute. */
const AUTOFOCUS_SELECTOR = "[data-autofocus], [autofocus]";

/**
 * The one dialog shell: overlay, fixed-width panel, header (title, optional
 * subtitle/icon, close button), body (children) and optional footer.
 */
export function Modal(props: ModalProps) {
	let content: HTMLDivElement | undefined;
	const size = (): ModalSize => props.size ?? "md";

	// Kobalte focuses the first tabbable element on open, which is the
	// header's close button. Focus the dialog's autofocus target instead, or
	// the dialog itself so Tab starts at its first control.
	const focusInitial = (event: Event) => {
		event.preventDefault();
		const target = Array.from(
			content?.querySelectorAll<HTMLElement>(AUTOFOCUS_SELECTOR) ?? [],
		).find((el) => el.getClientRects().length > 0);
		(target ?? content)?.focus();
	};

	const close = () => {
		if (!props.busy) props.onClose();
	};

	return (
		<Root
			open
			onOpenChange={(open) => {
				if (!open && !props.busy && props.closeOnEscape !== false)
					props.onClose();
			}}
		>
			<Portal>
				<Overlay class="dialog-overlay" />
				<Content
					class={`dialog dialog--${size()} ${props.class ?? ""}`.trim()}
					aria-label={props.title ? undefined : props.ariaLabel}
					ref={content}
					onOpenAutoFocus={focusInitial}
				>
					<Show when={props.title}>
						<DialogHeader
							title={props.title}
							subtitle={props.subtitle}
							icon={props.icon}
							close={props.closeButton === false ? undefined : close}
							closeDisabled={props.busy}
						>
							{props.headerContent}
						</DialogHeader>
					</Show>
					{props.children}
					<Show when={props.footer}>
						<DialogFooter>{props.footer}</DialogFooter>
					</Show>
				</Content>
			</Portal>
		</Root>
	);
}
