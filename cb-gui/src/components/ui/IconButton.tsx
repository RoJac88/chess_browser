import type { JSX } from "solid-js";
import { splitProps } from "solid-js";
import { Button } from "./Button";

export type IconButtonVariant = "default" | "primary" | "danger" | "success";
export type IconButtonSize = "sm" | "md";

interface IconButtonProps extends JSX.ButtonHTMLAttributes<HTMLButtonElement> {
	active?: boolean;
	variant?: IconButtonVariant;
	size?: IconButtonSize;
	children?: JSX.Element;
}

export function IconButton(props: IconButtonProps) {
	const [local, others] = splitProps(props, [
		"active",
		"variant",
		"size",
		"class",
		"classList",
		"children",
	]);

	return (
		<Button
			class={`icon-button ${local.variant && local.variant !== "default" ? `icon-button--${local.variant}` : ""} ${local.size === "sm" ? "icon-button--sm" : ""} ${local.active ? "icon-button--active" : ""} ${local.class ?? ""}`.trim()}
			classList={local.classList}
			{...others}
		>
			{local.children}
		</Button>
	);
}
