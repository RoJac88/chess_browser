import type { JSX } from "solid-js";
import { Show, splitProps } from "solid-js";
import "./Field.css";

interface FieldProps extends JSX.HTMLAttributes<HTMLDivElement> {
	label: JSX.Element;
	action?: JSX.Element;
	hint?: JSX.Element;
	children?: JSX.Element;
}

export function Field(props: FieldProps) {
	const [local, others] = splitProps(props, [
		"label",
		"action",
		"hint",
		"class",
		"classList",
		"children",
	]);

	return (
		<div
			class={`field ${local.class ?? ""}`.trim()}
			classList={local.classList}
			{...others}
		>
			<label class="field__label">{local.label}</label>
			<div class="field__row">
				{local.children}
				<Show when={local.action}>{local.action}</Show>
			</div>
			<Show when={local.hint}>
				<div class="field__hint">{local.hint}</div>
			</Show>
		</div>
	);
}
