import type { ActionId } from "../../actions";
import { toolbarIconSize } from "../../uiPreferences";
import { IconButton } from "./IconButton";

interface ToolbarButtonProps {
	dispatch: (id: ActionId) => void;
	action: ActionId;
	icon: (p: { size: number }) => import("solid-js").JSX.Element;
	title: string;
	ariaLabel?: string;
	disabled?: boolean;
	active?: boolean;
	variant?: "default" | "primary" | "danger" | "success";
	size?: "sm" | "md";
	iconSize?: number;
}

export function ToolbarButton(props: ToolbarButtonProps) {
	const Icon = props.icon;
	return (
		<IconButton
			active={props.active}
			variant={props.variant}
			size={props.size}
			disabled={props.disabled}
			title={props.title}
			aria-label={props.ariaLabel ?? props.title}
			onClick={() => props.dispatch(props.action)}
		>
			<Icon size={toolbarIconSize(props.iconSize ?? 20)} />
		</IconButton>
	);
}
