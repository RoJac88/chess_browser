import { NumberField } from "@kobalte/core/number-field";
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
	ariaLabel: string;
	disabled?: boolean;
}

export function NumberInput(props: NumberInputProps) {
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
				onInput={(event) => props.onInput(event.currentTarget.value)}
				onBlur={(event: FocusEvent) => {
					const target = event.currentTarget as HTMLInputElement | null;
					props.onBlur?.(target?.value ?? "");
				}}
			/>
		</NumberField>
	);
}
