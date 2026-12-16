import { Content, Overlay, Portal, Root } from "@kobalte/core/dialog";
import type { JSX } from "solid-js";

export type ModalSize = "sm" | "md" | "lg" | "xl";

interface ModalProps {
	onClose: () => void;
	busy?: boolean;
	closeOnEscape?: boolean;
	ariaLabel?: string;
	/** Fixed width: sm 400, md 520 (default), lg 680, xl 880 px. */
	size?: ModalSize;
	/** Legacy alias for size="lg". */
	wide?: boolean;
	class?: string;
	children?: JSX.Element;
}

/** Inside a dialog, opt-in autofocus targets: `data-autofocus` (set by
 * LabeledTextField) or the native `autofocus` attribute. */
const AUTOFOCUS_SELECTOR = "[data-autofocus], [autofocus]";

export function Modal(props: ModalProps) {
	let content: HTMLDivElement | undefined;
	const size = (): ModalSize => props.size ?? (props.wide ? "lg" : "md");

	// Kobalte focuses the first tabbable element on open, which is the header's
	// close button whenever there is one. Honor an explicit autofocus target.
	const focusInitial = (event: Event) => {
		const target = Array.from(
			content?.querySelectorAll<HTMLElement>(AUTOFOCUS_SELECTOR) ?? [],
		).find((el) => el.getClientRects().length > 0);
		if (!target) return;
		event.preventDefault();
		target.focus();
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
					class={`dialog dialog--${size()} ${props.wide ? "dialog--wide" : ""} ${props.class ?? ""}`.trim()}
					aria-label={props.ariaLabel}
					ref={content}
					onOpenAutoFocus={focusInitial}
				>
					{props.children}
				</Content>
			</Portal>
		</Root>
	);
}
