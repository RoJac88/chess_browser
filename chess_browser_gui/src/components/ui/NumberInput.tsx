import { NumberField } from "@kobalte/core/number-field";
import { createSignal } from "solid-js";
import { useFormFieldControl } from "./FormField";
import "./NumberInput.css";

interface NumberInputProps {
	defaultValue: string;
	value?: string;
	onInput: (value: string) => void;
	onBlur?: (value: string) => void;
	ref?: (el: HTMLInputElement) => void;
	min?: number;
	max?: number;
	step?: number;
	class?: string;
	size?: "default" | "numeric" | "date";
	placeholder?: string;
	/** Needed only outside a FormField, which supplies the name. */
	ariaLabel?: string;
	disabled?: boolean;
}

export function NumberInput(props: NumberInputProps) {
	// With `format={false}`, Kobalte renders an empty value as Number("") = 0,
	// so empty optional fields showed "0" (hiding the placeholder) and could not
	// be cleared. Track the text and render "" ourselves when it is empty.
	const [uncontrolledText, setUncontrolledText] = createSignal(
		props.defaultValue,
	);
	// Kobalte owns the input's id, so link to a FormField label by reference.
	const field = useFormFieldControl("labelledby");
	const text = () =>
		props.value !== undefined ? props.value : uncontrolledText();

	return (
		<NumberField
			class={`ui-number-input ui-number-input--${props.size ?? "default"} ${props.class ?? ""}`.trim()}
			defaultValue={props.defaultValue}
			value={props.value}
			minValue={props.min}
			maxValue={props.max}
			step={props.step}
			changeOnWheel={false}
			format={false}
			aria-label={props.ariaLabel}
			disabled={props.disabled}
		>
			<NumberField.Input
				ref={props.ref}
				placeholder={props.placeholder}
				inputMode="numeric"
				aria-labelledby={props.ariaLabel ? undefined : field?.labelId}
				// undefined falls through to Kobalte's own value.
				value={text() === "" ? "" : undefined}
				onInput={(event) => {
					setUncontrolledText(event.currentTarget.value);
					props.onInput(event.currentTarget.value);
				}}
				onBlur={(event: FocusEvent) => {
					const target = event.currentTarget as HTMLInputElement | null;
					props.onBlur?.(target?.value ?? "");
				}}
			/>
		</NumberField>
	);
}
