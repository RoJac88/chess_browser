import type { JSX } from "solid-js";
import { splitProps } from "solid-js";
import "./EmptyState.css";

export type EmptyStateVariant = "fill" | "padded";

interface EmptyStateProps extends JSX.HTMLAttributes<HTMLDivElement> {
	message: JSX.Element;
	variant?: EmptyStateVariant;
}

export function EmptyState(props: EmptyStateProps) {
	const [local, others] = splitProps(props, [
		"message",
		"variant",
		"class",
		"classList",
	]);

	return (
		<div
			class={`empty-state empty-state--${local.variant ?? "fill"} ${local.class ?? ""}`.trim()}
			classList={local.classList}
			{...others}
		>
			{local.message}
		</div>
	);
}
