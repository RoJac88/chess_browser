import { Tooltip } from "@kobalte/core/tooltip";
import type { JSX } from "solid-js";
import { toolbarIconSize } from "../../uiPreferences";
import "./Tooltip.css";

export function IconTooltipButton(props: {
	icon: (p: { size: number }) => JSX.Element;
	label: string;
	disabled?: boolean;
	onClick?: () => void;
	size?: number;
	class?: string;
	/** Extra class for the tooltip content; defaults to the shared style. */
	tooltipClass?: string;
}): JSX.Element {
	const Icon = props.icon;
	return (
		<Tooltip>
			<Tooltip.Trigger
				class={props.class ?? "icon-button"}
				disabled={props.disabled}
				onClick={props.onClick}
				aria-label={props.label}
			>
				<Icon size={toolbarIconSize(props.size ?? 14)} />
			</Tooltip.Trigger>
			<Tooltip.Portal>
				<Tooltip.Content
					class={`ui-tooltip ${props.tooltipClass ?? ""}`.trim()}
				>
					{props.label}
				</Tooltip.Content>
			</Tooltip.Portal>
		</Tooltip>
	);
}
