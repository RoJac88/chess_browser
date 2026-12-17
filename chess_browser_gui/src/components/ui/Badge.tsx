import type { JSX } from "solid-js";

export type BadgeVariant =
	| "success"
	| "warning"
	| "neutral"
	| "danger"
	| "info";

/** Small status pill. Styles live in ui.css (`.badge`). */
export function Badge(props: {
	variant: BadgeVariant;
	children: JSX.Element;
	class?: string;
	title?: string;
}): JSX.Element {
	return (
		<span
			class={`badge badge--${props.variant} ${props.class ?? ""}`.trim()}
			title={props.title}
		>
			{props.children}
		</span>
	);
}
