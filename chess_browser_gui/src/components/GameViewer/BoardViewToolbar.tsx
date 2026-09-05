import type { ActionId } from "../../actions";
import { toolbarIconSize } from "../../uiPreferences";
import {
	DrawingIcon,
	EyeSlashIcon,
	ForwardStepIcon,
	GearIcon,
	MoveIcon,
} from "../icons";
import { IconButton } from "../ui/IconButton";
import { ToolbarButton } from "../ui/ToolbarButton";
import "./BoardViewToolbar.css";

interface BoardViewToolbarProps {
	dispatch: (id: ActionId) => void;
	showDrawingShapes: boolean;
	showNavButtons: boolean;
}

export function BoardViewToolbar(props: BoardViewToolbarProps) {
	return (
		<div
			role="toolbar"
			class="board-view-toolbar"
			aria-label="Board view controls"
		>
			<IconButton
				size="sm"
				title={
					props.showDrawingShapes
						? "Hide board drawings"
						: "Show board drawings"
				}
				aria-label={
					props.showDrawingShapes
						? "Hide board drawings"
						: "Show board drawings"
				}
				onClick={() => props.dispatch("board.toggle-drawings")}
			>
				{props.showDrawingShapes ? (
					<EyeSlashIcon size={toolbarIconSize(14)} />
				) : (
					<DrawingIcon size={toolbarIconSize(14)} />
				)}
			</IconButton>
			<ToolbarButton
				dispatch={props.dispatch}
				action="board.flip"
				icon={MoveIcon}
				title="Flip board"
				ariaLabel="Flip board"
				size="sm"
				iconSize={14}
			/>
			<IconButton
				size="sm"
				title={
					props.showNavButtons
						? "Hide navigation buttons"
						: "Show navigation buttons"
				}
				aria-label={
					props.showNavButtons
						? "Hide navigation buttons"
						: "Show navigation buttons"
				}
				onClick={() => props.dispatch("board.toggle-nav")}
			>
				{props.showNavButtons ? (
					<EyeSlashIcon size={toolbarIconSize(14)} />
				) : (
					<ForwardStepIcon size={toolbarIconSize(14)} />
				)}
			</IconButton>
			<ToolbarButton
				dispatch={props.dispatch}
				action="board.open-settings"
				icon={GearIcon}
				title="Board and pieces settings"
				ariaLabel="Board and pieces settings"
				size="sm"
				iconSize={14}
			/>
		</div>
	);
}
