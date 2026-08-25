import { SegmentedControl } from "@kobalte/core/segmented-control";
import { For, type JSX, Show } from "solid-js";
import "./SectionSwitcher.css";

export interface SectionSwitcherSection {
	id: string;
	label: string;
	icon?: JSX.Element;
}

interface SectionSwitcherProps {
	value: string;
	onChange: (id: string) => void;
	sections: SectionSwitcherSection[];
	ariaLabel?: string;
	class?: string;
}

export function SectionSwitcher(props: SectionSwitcherProps) {
	return (
		<SegmentedControl
			class={`section-switcher ${props.class ?? ""}`.trim()}
			value={props.value}
			onChange={(id) => props.onChange(id)}
			aria-label={props.ariaLabel ?? "Sections"}
		>
			<SegmentedControl.Indicator class="section-switcher__indicator" />
			<For each={props.sections}>
				{(section) => (
					<SegmentedControl.Item
						value={section.id}
						class="section-switcher__item"
					>
						<SegmentedControl.ItemInput class="section-switcher__item-input" />
						<SegmentedControl.ItemControl class="section-switcher__item-control">
							<SegmentedControl.ItemLabel class="section-switcher__item-label">
								<Show when={section.icon}>
									<span class="section-switcher__icon" aria-hidden="true">
										{section.icon}
									</span>
								</Show>
								<span class="section-switcher__text">{section.label}</span>
							</SegmentedControl.ItemLabel>
						</SegmentedControl.ItemControl>
					</SegmentedControl.Item>
				)}
			</For>
		</SegmentedControl>
	);
}
