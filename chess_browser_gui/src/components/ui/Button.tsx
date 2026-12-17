import { Button as KobalteButton } from "@kobalte/core/button";
import type { JSX } from "solid-js";
import { splitProps } from "solid-js";

export type ButtonVariant =
	| "default"
	| "cancel"
	| "primary"
	| "danger"
	| "success"
	| "warning"
	| "ghost";

interface ButtonProps extends JSX.ButtonHTMLAttributes<HTMLButtonElement> {
	variant?: ButtonVariant;
	size?: "sm" | "md" | "lg";
	children?: JSX.Element;
}

export function Button(props: ButtonProps) {
	const [local, others] = splitProps(props, [
		"variant",
		"size",
		"class",
		"classList",
		"children",
	]);

	return (
		<KobalteButton
			as="button"
			class={`btn ${local.variant && local.variant !== "default" ? `btn--${local.variant}` : ""} ${local.size === "sm" || local.size === "lg" ? `btn--${local.size}` : ""} ${local.class ?? ""}`.trim()}
			classList={local.classList}
			{...others}
		>
			{local.children}
		</KobalteButton>
	);
}
