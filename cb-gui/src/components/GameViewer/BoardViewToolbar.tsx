import { toolbarIconSize } from "../../uiPreferences";
import { useGameViewerConfig } from "../../stores/gameViewerConfigStore";
import {
	DrawingIcon,
	EyeSlashIcon,
	GearIcon,
	MoveIcon,
} from "../icons";
import { IconButton } from "../ui/IconButton";
import "./BoardViewToolbar.css";

interface BoardViewToolbarProps {
	onOpenSettings: () => void;
}

export function BoardViewToolbar(props: BoardViewToolbarProps) {
	const configStore = useGameViewerConfig();
	return (
		<div class="board-view-toolbar" aria-label="Board view controls">
			<IconButton
				size="sm"
				title={
					configStore.showDrawingShapes()
						? "Hide board drawings"
						: "Show board drawings"
				}
				aria-label={
					configStore.showDrawingShapes()
						? "Hide board drawings"
						: "Show board drawings"
				}
				onClick={() => configStore.setShowDrawingShapes((v) => !v)}
			>
				{configStore.showDrawingShapes() ? (
					<DrawingIcon size={toolbarIconSize(14)} />
				) : (
					<EyeSlashIcon size={toolbarIconSize(14)} />
				)}
			</IconButton>
			<IconButton
				size="sm"
				title="Flip board"
				aria-label="Flip board"
				onClick={() => configStore.setBoardOrientation((o) => o === "white" ? "black" : "white")}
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
