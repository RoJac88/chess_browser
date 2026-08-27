import type { JSX } from "solid-js";
import { splitProps } from "solid-js";

interface ToolbarProps extends JSX.HTMLAttributes<HTMLDivElement> {
	children?: JSX.Element;
}

export function Toolbar(props: ToolbarProps) {
	const [local, others] = splitProps(props, ["class", "classList", "children"]);

	return (
		<div
			class={`toolbar ${local.class ?? ""}`.trim()}
			classList={local.classList}
			{...others}
		>
			{local.children}
		</div>
	);
}

export function ToolbarSpacer() {
	return <div class="toolbar__spacer" />;
}
