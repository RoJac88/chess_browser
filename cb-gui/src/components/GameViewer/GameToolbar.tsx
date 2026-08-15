import { toolbarIconSize } from "../../uiPreferences";
import {
	CopyIcon,
	EditIcon,
	EraserIcon,
	PasteIcon,
	RedoIcon,
	SaveIcon,
	UndoIcon,
} from "../icons";
import { IconButton } from "../ui/IconButton";
import { Toolbar } from "../ui/Toolbar";
import "./GameToolbar.css";

interface GameToolbarProps {
	onSave: () => void;
	onEditMetadata: () => void;
	isSaving: boolean;
	onUndo: () => void;
	onRedo: () => void;
	canUndo: boolean;
	canRedo: boolean;
	onCopyGame: () => void;
	onPasteGame: () => void;
	onClearAnnotations: () => void;
}

export function GameToolbar(props: GameToolbarProps) {
	return (
		<Toolbar class="game-toolbar">
			<IconButton
				disabled={props.isSaving}
				title={props.isSaving ? "Saving game..." : "Save game"}
				onClick={props.onSave}
			>
				{props.isSaving ? (
					<span class="spinner spinner--mini" aria-label="Saving game" />
				) : (
					<SaveIcon size={toolbarIconSize(20)} />
				)}
			</IconButton>
			<IconButton
				disabled={props.isSaving}
				title="Edit game metadata"
				onClick={props.onEditMetadata}
			>
				<EditIcon size={toolbarIconSize(20)} />
			</IconButton>
			<IconButton
				disabled={!props.canUndo}
				title="Undo (Ctrl+Z)"
				onClick={props.onUndo}
			>
				<UndoIcon size={toolbarIconSize(20)} />
			</IconButton>
			<IconButton
				disabled={!props.canRedo}
				title="Redo (Ctrl+Shift+Z)"
				onClick={props.onRedo}
			>
				<RedoIcon size={toolbarIconSize(20)} />
			</IconButton>
			<IconButton title="Copy game (Ctrl+C)" onClick={props.onCopyGame}>
				<CopyIcon size={toolbarIconSize(20)} />
			</IconButton>
			<IconButton title="Paste game (Ctrl+V)" onClick={props.onPasteGame}>
				<PasteIcon size={toolbarIconSize(20)} />
			</IconButton>
			<IconButton title="Clear annotations" onClick={props.onClearAnnotations}>
				<EraserIcon size={toolbarIconSize(20)} />
			</IconButton>
		</Toolbar>
	);
}
