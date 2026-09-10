import type { JSX } from "solid-js";

type BadgeVariant = "success" | "warning" | "neutral" | "danger";

export function Badge(props: {
	variant: BadgeVariant;
	children: JSX.Element;
	class?: string;
	title?: string;
}): JSX.Element {
	const base = props.class ?? "";
	const extra = base ? ` ${base}--${props.variant}` : "";
	return (
		<span
			class={`badge badge--${props.variant} ${base}${extra}`}
			title={props.title}
		>
			{props.children}
		</span>
	);
}
