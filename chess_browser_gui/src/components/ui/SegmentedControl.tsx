import { SegmentedControl as KSegmentedControl } from "@kobalte/core/segmented-control";
import type { JSX } from "solid-js";
import { For } from "solid-js";
import { useFormFieldControl } from "./FormField";
import "./SegmentedControl.css";

export interface SegmentOption<T extends string> {
	value: T;
	label: JSX.Element;
	disabled?: boolean;
}

interface SegmentedControlProps<T extends string> {
	options: readonly SegmentOption<T>[];
	value: T;
	onChange: (value: T) => void;
	/** "sm" for compact filters; "md" matches the other controls. */
	size?: "sm" | "md";
	/** Segments share the full width instead of sizing to their labels. */
	stretch?: boolean;
	disabled?: boolean;
	/** Needed only outside a FormField, which supplies the name. */
	ariaLabel?: string;
	class?: string;
}

/** One-of-few choice shown as joined buttons (a radio group underneath:
 * arrow keys move the selection). Use instead of a select when all
 * options fit on one line. */
export function SegmentedControl<T extends string>(
	props: SegmentedControlProps<T>,
) {
	const field = useFormFieldControl("labelledby");
	return (
		<KSegmentedControl
			class={`segmented segmented--${props.size ?? "md"} ${props.stretch ? "segmented--stretch" : ""} ${props.class ?? ""}`.trim()}
			value={props.value}
			onChange={(value) => props.onChange(value as T)}
			disabled={props.disabled}
			aria-label={props.ariaLabel}
			aria-labelledby={props.ariaLabel ? undefined : field?.labelId}
		>
			<For each={props.options}>
				{(option) => (
					<KSegmentedControl.Item
						value={option.value}
						disabled={option.disabled}
						class="segmented__item"
					>
						<KSegmentedControl.ItemInput class="segmented__input" />
						<KSegmentedControl.ItemLabel class="segmented__label">
							{option.label}
						</KSegmentedControl.ItemLabel>
					</KSegmentedControl.Item>
				)}
			</For>
		</KSegmentedControl>
	);
}
