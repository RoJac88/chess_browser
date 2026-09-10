import { ToggleButton } from "@kobalte/core/toggle-button";
import { Tooltip } from "@kobalte/core/tooltip";
import { For, Show } from "solid-js";
import {
	type NagCategory,
	type NagOption,
	nagQuality,
	nagSymbolStr,
} from "../../lib/nagRegistry";
import "./NagToggleGroup.css";

interface NagToggleGroupProps {
	category: NagCategory;
	options: NagOption[];
	selected: number[];
	conflict: boolean;
	conflictHint: string;
	onClick: (nag: number) => void;
}

export function NagToggleGroup(props: NagToggleGroupProps) {
	// Deliberately not IconTooltipButton: the triggers here are a text badge
	// and ToggleButtons with per-option pressed/conflict styling, which the
	// icon-button wrapper cannot express. Tooltip *content* still follows the
	// shared surface/border/padding rules (see ui/Tooltip.css).
	return (
		<div
			class="nag-group"
			classList={{ "nag-group--conflict": props.conflict }}
		>
			<div class="nag-group__header">
				<span class="nag-group__title">{props.category.title}</span>
				<Show when={props.conflict}>
					<Tooltip>
						<Tooltip.Trigger
							class="nag-group__badge"
							aria-label="Conflicting annotations"
						>
							!
						</Tooltip.Trigger>
						<Tooltip.Portal>
							<Tooltip.Content class="nag-group__tooltip">
								{props.conflictHint}
							</Tooltip.Content>
						</Tooltip.Portal>
					</Tooltip>
				</Show>
			</div>
			<Show when={props.conflict}>
				<div class="nag-group__conflict-hint">{props.conflictHint}</div>
			</Show>
			<div class="nag-group__options">
				<For each={props.options}>
					{(option) => {
						const pressed = () => props.selected.includes(option.nag);
						const symbol = nagSymbolStr(option.nag);
						return (
							<Tooltip>
								<Tooltip.Trigger
									as={ToggleButton}
									class="nag-group__option"
									classList={{
										"nag-group__option--pressed": pressed(),
										"nag-group__option--conflict": pressed() && props.conflict,
									}}
									pressed={pressed()}
									aria-label={option.label}
									onChange={() => props.onClick(option.nag)}
								>
									<span
										class={`nag-group__symbol nag-group__symbol--${nagQuality(option.nag)}`}
									>
										{symbol}
									</span>
								</Tooltip.Trigger>
								<Tooltip.Portal>
									<Tooltip.Content class="nag-group__tooltip">
										{option.label}
									</Tooltip.Content>
								</Tooltip.Portal>
							</Tooltip>
						);
					}}
				</For>
			</div>
		</div>
	);
}
