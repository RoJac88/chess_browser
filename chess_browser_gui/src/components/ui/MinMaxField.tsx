interface MinMaxFieldProps {
	min: string;
	max: string;
	onMinChange: (value: string) => void;
	onMaxChange: (value: string) => void;
	minPlaceholder?: string;
	maxPlaceholder?: string;
	class?: string;
}

export function MinMaxField(props: MinMaxFieldProps) {
	return (
		<div class={`form-range ${props.class ?? ""}`.trim()}>
			<NumberInput
				defaultValue={props.min}
				value={props.min}
				size="numeric"
				placeholder={props.minPlaceholder}
				onInput={props.onMinChange}
				ariaLabel="Minimum"
			/>
			<span class="form-range__separator" aria-hidden="true">
				–
			</span>
			<NumberInput
				defaultValue={props.max}
				value={props.max}
				size="numeric"
				placeholder={props.maxPlaceholder}
				onInput={props.onMaxChange}
				ariaLabel="Maximum"
			/>
		</div>
	);
}

import { NumberInput } from "./NumberInput";
