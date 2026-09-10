import { Switch as KobalteSwitch } from "@kobalte/core/switch";
import type { JSX } from "solid-js";
import { Show } from "solid-js";
import "./Switch.css";

/**
 * Shared switch primitive: Kobalte's `Switch` with the app-standard pill
 * control and thumb. Mirrors `CheckboxRow`: an optional visible `label` or,
 * for labelless inline toggles, an `ariaLabel` on the input.
 */

interface UiSwitchProps {
	checked: boolean;
	onChange: (checked: boolean) => void;
	label?: JSX.Element;
	ariaLabel?: string;
	disabled?: boolean;
	class?: string;
}

export function UiSwitch(props: UiSwitchProps) {
	return (
		<KobalteSwitch
			class={`ui-switch ${props.class ?? ""}`.trim()}
			checked={props.checked}
			disabled={props.disabled}
			onChange={props.onChange}
		>
			<KobalteSwitch.Input
				class="ui-switch__input"
				aria-label={props.ariaLabel}
			/>
			<KobalteSwitch.Control class="ui-switch__control">
				<KobalteSwitch.Thumb class="ui-switch__thumb" />
			</KobalteSwitch.Control>
			<Show when={props.label}>
				<KobalteSwitch.Label class="ui-switch__label">
					{props.label}
				</KobalteSwitch.Label>
			</Show>
		</KobalteSwitch>
	);
}
