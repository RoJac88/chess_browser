import { For, type JSX, Show } from "solid-js";
import "./TabsBar.css";

export interface TabsBarTab {
	id: string;
	label: string;
	icon?: JSX.Element;
	/** Small count shown after the label (e.g. active tasks). */
	badge?: number | null;
}

interface TabsBarProps {
	value: string;
	onChange: (tab: string) => void;
	tabs: TabsBarTab[];
	ariaLabel?: string;
	class?: string;
}

/** Switches between panes: the one tab pattern for pane navigation, in
 * windows and dialogs alike. */
export function TabsBar(props: TabsBarProps) {
	return (
		<div
			class={`tabs-bar ${props.class ?? ""}`.trim()}
			role="tablist"
			aria-label={props.ariaLabel}
		>
			<For each={props.tabs}>
				{(tab) => (
					<button
						type="button"
						role="tab"
						class="tabs-bar__trigger"
						classList={{ "tabs-bar__trigger--active": props.value === tab.id }}
						aria-selected={props.value === tab.id}
						onClick={() => props.onChange(tab.id)}
					>
						<Show when={tab.icon}>
							<span class="tabs-bar__icon" aria-hidden="true">
								{tab.icon}
							</span>
						</Show>
						{tab.label}
						<Show when={tab.badge}>
							<span class="tabs-bar__badge">{tab.badge}</span>
						</Show>
					</button>
				)}
			</For>
		</div>
	);
}
