import { toolbarIconSize } from "../../uiPreferences";
import {
	DrawingIcon,
	EyeSlashIcon,
	GearIcon,
	MoveIcon,
} from "../icons";
import { IconButton } from "../ui/IconButton";
import "./BoardViewToolbar.css";

interface BoardViewToolbarProps {
	showDrawingShapes: boolean;
	onToggleDrawingShapes: () => void;
	onFlip: () => void;
	onOpenSettings: () => void;
}

export function BoardViewToolbar(props: BoardViewToolbarProps) {
	return (
		<div class="board-view-toolbar" aria-label="Board view controls">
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
				onClick={props.onToggleDrawingShapes}
			>
				{props.showDrawingShapes ? (
					<DrawingIcon size={toolbarIconSize(14)} />
				) : (
					<EyeSlashIcon size={toolbarIconSize(14)} />
				)}
			</IconButton>
			<IconButton
				size="sm"
				title="Flip board"
				aria-label="Flip board"
				onClick={props.onFlip}
			>
				<MoveIcon size={toolbarIconSize(14)} />
			</IconButton>
			<IconButton
				size="sm"
				title="Board and pieces settings"
				aria-label="Board and pieces settings"
				onClick={props.onOpenSettings}
			>
				<GearIcon size={toolbarIconSize(14)} />
			</IconButton>
		</div>
	);
}
