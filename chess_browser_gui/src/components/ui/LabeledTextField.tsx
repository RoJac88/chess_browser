import { TextField } from "@kobalte/core/text-field";
import type { JSX } from "solid-js";
import { Show, splitProps } from "solid-js";
import { useAction } from "../../actions";

interface LabeledTextFieldProps {
	label?: JSX.Element;
	ariaLabel?: string;
	value: string;
	onChange: (value: string) => void;
	placeholder?: string;
	autofocus?: boolean;
	onEnter?: () => void;
	disabled?: boolean;
	/** Control size; "lg" is for the single most important input of a dialog. */
	size?: "sm" | "md" | "lg";
	class?: string;
	classList?: Record<string, boolean>;
}

export function LabeledTextField(props: LabeledTextFieldProps) {
	let input: HTMLInputElement | undefined;
	const [local, others] = splitProps(props, [
		"label",
		"ariaLabel",
		"value",
		"onChange",
		"placeholder",
		"autofocus",
		"onEnter",
		"disabled",
		"size",
		"class",
		"classList",
	]);
	useAction({
		id: "name-dialog.submit",
		when: (e) => e.target === input && !!local.onEnter,
		run: () => local.onEnter?.(),
		preventDefault: false,
		allowInEditable: true,
	});

	return (
		<TextField
			class={`form-field ${local.class ?? ""}`.trim()}
			classList={local.classList}
			value={local.value}
			onChange={local.onChange}
			disabled={local.disabled}
			{...others}
		>
			<Show when={local.label}>
				<TextField.Label class="form-field__label">
					{local.label}
				</TextField.Label>
			</Show>
			<TextField.Input
				class={`text-input ${local.size && local.size !== "md" ? `text-input--${local.size}` : ""}`.trim()}
				placeholder={local.placeholder}
				aria-label={local.ariaLabel}
				data-autofocus={local.autofocus ? "" : undefined}
				ref={(el: HTMLInputElement) => {
					input = el;
					if (local.autofocus) el?.focus();
				}}
			/>
		</TextField>
	);
}
