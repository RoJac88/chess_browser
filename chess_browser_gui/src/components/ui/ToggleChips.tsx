import type { JSX } from "solid-js";
import { For } from "solid-js";
import "./ToggleChips.css";

export interface ChipOption<T extends string> {
	value: T;
	label: JSX.Element;
}

interface ToggleChipsProps<T extends string> {
	options: readonly ChipOption<T>[];
	selected: ReadonlySet<T>;
	onToggle: (value: T, on: boolean) => void;
	class?: string;
}

/** Any-of-many choice as a wrapping row of pill toggles. Wrap in a
 * FormField: it names the group. */
export function ToggleChips<T extends string>(props: ToggleChipsProps<T>) {
	return (
		<div class={`toggle-chips ${props.class ?? ""}`.trim()}>
			<For each={props.options}>
				{(option) => {
					const on = () => props.selected.has(option.value);
					return (
						<button
							type="button"
							class="toggle-chip"
							classList={{ "toggle-chip--on": on() }}
							aria-pressed={on()}
							onClick={() => props.onToggle(option.value, !on())}
						>
							{option.label}
						</button>
					);
				}}
			</For>
		</div>
	);
}
