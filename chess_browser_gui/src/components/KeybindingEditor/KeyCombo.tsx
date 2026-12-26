import { For } from "solid-js";
import { bindingKeys } from "../../lib/keybindings";

/** A binding drawn as key caps (`Primary+S` → Ctrl S), nested `<kbd>`s
 * as HTML specifies for a key combination. */
export function KeyCombo(props: { binding: string; class?: string }) {
	return (
		<kbd class={`key-combo ${props.class ?? ""}`.trim()}>
			<For each={bindingKeys(props.binding)}>
				{(key) => <kbd class="key-combo__key">{key}</kbd>}
			</For>
		</kbd>
	);
}

/** Caps for modifiers held while a shortcut is being typed. */
export function HeldKeys(props: { keys: string[] }) {
	return (
		<kbd class="key-combo">
			<For each={props.keys}>
				{(key) => <kbd class="key-combo__key">{key}</kbd>}
			</For>
		</kbd>
	);
}
