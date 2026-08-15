import type { JSX } from "solid-js";
import { splitProps } from "solid-js";
import "./LoadingState.css";

interface LoadingStateProps extends JSX.HTMLAttributes<HTMLDivElement> {
	label?: JSX.Element;
}

export function LoadingState(props: LoadingStateProps) {
	const [local, others] = splitProps(props, ["label", "class", "classList"]);

	return (
		<div
			class={`loading-state ${local.class ?? ""}`.trim()}
			classList={local.classList}
			{...others}
		>
			<span class="spinner spinner--mini" aria-hidden="true" />
			{local.label}
		</div>
	);
}
