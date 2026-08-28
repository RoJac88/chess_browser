import { Checkbox } from "@kobalte/core/checkbox";
import type { JSX } from "solid-js";
import { Show, splitProps } from "solid-js";
import "./CheckboxRow.css";

interface CheckboxRowProps {
	checked: boolean;
	onChange: (checked: boolean) => void;
	label?: JSX.Element;
	ariaLabel?: string;
	disabled?: boolean;
	indeterminate?: boolean;
	class?: string;
	classList?: Record<string, boolean>;
}

export function CheckboxRow(props: CheckboxRowProps) {
	const [local, others] = splitProps(props, [
		"checked",
		"onChange",
		"label",
		"ariaLabel",
		"disabled",
		"indeterminate",
		"class",
		"classList",
	]);

	return (
		<Checkbox
			class={`checkbox-row ${local.class ?? ""}`.trim()}
			classList={local.classList}
			checked={local.checked}
			onChange={local.onChange}
			disabled={local.disabled}
			indeterminate={local.indeterminate}
			{...others}
		>
			<Checkbox.Input
				class="checkbox-row__input"
				aria-label={local.ariaLabel}
			/>
			<Checkbox.Control class="checkbox-row__control">
				<Checkbox.Indicator class="checkbox-row__indicator">
					✓
				</Checkbox.Indicator>
			</Checkbox.Control>
			<Show when={local.label}>
				<Checkbox.Label class="checkbox-row__label">
					{local.label}
				</Checkbox.Label>
			</Show>
		</Checkbox>
	);
}
