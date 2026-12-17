import type { JSX } from "solid-js";
import { createSignal, createUniqueId, Show } from "solid-js";
import { ChevronRightIcon } from "../icons";
import "./Disclosure.css";

interface DisclosureProps {
	/** Trigger text, e.g. "Advanced". */
	label: JSX.Element;
	/** Small count or status shown after the label (e.g. overrides set). */
	badge?: JSX.Element;
	defaultOpen?: boolean;
	class?: string;
	children?: JSX.Element;
}

/** A collapsible group of secondary settings ("Advanced"). The one
 * show/hide pattern for optional form sections. */
export function Disclosure(props: DisclosureProps) {
	const [open, setOpen] = createSignal(props.defaultOpen ?? false);
	const contentId = createUniqueId();
	return (
		<div class={`disclosure ${props.class ?? ""}`.trim()}>
			<button
				type="button"
				class="disclosure__trigger"
				aria-expanded={open()}
				aria-controls={contentId}
				onClick={() => setOpen((value) => !value)}
			>
				<ChevronRightIcon
					size={11}
					class="disclosure__chevron"
					classList={{ "disclosure__chevron--open": open() }}
				/>
				<span>{props.label}</span>
				<Show when={props.badge}>
					<span class="disclosure__badge">{props.badge}</span>
				</Show>
			</button>
			<Show when={open()}>
				<div id={contentId} class="disclosure__content">
					{props.children}
				</div>
			</Show>
		</div>
	);
}
