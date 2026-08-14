import { NumberField } from "@kobalte/core/number-field";
import "./NumberInput.css";

interface NumberInputProps {
	defaultValue: string;
	onInput: (value: string) => void;
	min?: number;
	max?: number;
	step?: number;
	class?: string;
	ariaLabel: string;
}

export function NumberInput(props: NumberInputProps) {
	return (
		<NumberField
			class={`ui-number-input ${props.class ?? ""}`.trim()}
			defaultValue={props.defaultValue}
			minValue={props.min}
			maxValue={props.max}
			step={props.step}
			changeOnWheel={false}
			format={false}
			aria-label={props.ariaLabel}
		>
			<NumberField.Input
				onInput={(event) => props.onInput(event.currentTarget.value)}
			/>
		</NumberField>
	);
}
