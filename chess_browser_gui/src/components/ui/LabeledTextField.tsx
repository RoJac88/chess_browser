import type { JSX } from "solid-js";
import { Show, splitProps } from "solid-js";
import { useAction } from "../../actions";
import { FormField } from "./FormField";
import { TextInput } from "./TextInput";

interface LabeledTextFieldProps {
	/** Renders a FormField around the input. Omit when the input already
	 * sits inside a FormField (it then links to that field's label). */
	label?: JSX.Element;
	hint?: JSX.Element;
	ariaLabel?: string;
	value: string;
	onChange: (value: string) => void;
	placeholder?: string;
	autofocus?: boolean;
	onEnter?: () => void;
	disabled?: boolean;
	/** Control size; "lg" is for the single most important input of a dialog. */
	size?: "sm" | "md" | "lg";
	/** Applied to the FormField when `label` is set, otherwise to the input. */
	class?: string;
	classList?: Record<string, boolean>;
}

export function LabeledTextField(props: LabeledTextFieldProps) {
	let input: HTMLInputElement | undefined;
	const [local] = splitProps(props, [
		"label",
		"hint",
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

	const control = (withClass: boolean) => (
		<TextInput
			ref={(el: HTMLInputElement) => {
				input = el;
			}}
			value={local.value}
			onInput={(event) => local.onChange(event.currentTarget.value)}
			placeholder={local.placeholder}
			aria-label={local.ariaLabel}
			disabled={local.disabled}
			autofocus={local.autofocus}
			size={local.size}
			class={withClass ? local.class : undefined}
			classList={withClass ? local.classList : undefined}
		/>
	);

	return (
		<Show when={local.label} fallback={control(true)}>
			<FormField
				label={local.label}
				hint={local.hint}
				class={local.class}
				classList={local.classList}
			>
				{control(false)}
			</FormField>
		</Show>
	);
}
