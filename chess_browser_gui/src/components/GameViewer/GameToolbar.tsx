import type { ActionId } from "../../actions";
import { useGameStore } from "../../stores/gameStore";
import { toolbarIconSize } from "../../uiPreferences";
import {
	BoardEditorIcon,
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
	dispatch: (id: ActionId) => void;
	isSaving: boolean;
	isReadOnly?: boolean;
}

export function GameToolbar(props: GameToolbarProps) {
	const store = useGameStore();
	const readOnly = () => !!props.isReadOnly;
	return (
		<Toolbar class="game-toolbar">
			<IconButton
				disabled={props.isSaving || readOnly()}
				title={
					readOnly()
						? "ChessBase databases are read-only — copy the game to a writable database to edit"
						: props.isSaving
							? "Saving game..."
							: "Save game (Ctrl+S)"
				}
				onClick={() => props.dispatch("game.save")}
			>
				{props.isSaving ? (
					<span
						role="status"
						class="spinner spinner--mini"
						aria-label="Saving game"
					/>
				) : (
					<SaveIcon size={toolbarIconSize(20)} />
				)}
			</IconButton>
			<IconButton
				disabled={props.isSaving || readOnly()}
				title={
					readOnly()
						? "ChessBase databases are read-only"
						: "Edit game metadata"
				}
				onClick={() => props.dispatch("game.edit-metadata")}
			>
				<EditIcon size={toolbarIconSize(20)} />
			</IconButton>
			<IconButton
				title="Set up position (F4)"
				aria-label="Set up position"
				onClick={() => props.dispatch("game.set-position")}
			>
				<BoardEditorIcon size={toolbarIconSize(20)} />
			</IconButton>
			<IconButton
				disabled={!store.canUndo()}
				title="Undo (Ctrl+Z)"
				onClick={() => props.dispatch("game.undo")}
			>
				<UndoIcon size={toolbarIconSize(20)} />
			</IconButton>
			<IconButton
				disabled={!store.canRedo()}
				title="Redo (Ctrl+Shift+Z)"
				onClick={() => props.dispatch("game.redo")}
			>
				<RedoIcon size={toolbarIconSize(20)} />
			</IconButton>
			<IconButton
				title="Copy game (Ctrl+C)"
				onClick={() => props.dispatch("game.copy")}
			>
				<CopyIcon size={toolbarIconSize(20)} />
			</IconButton>
			<IconButton
				title="Paste game or position (Ctrl+V)"
				onClick={() => props.dispatch("game.paste")}
			>
				<PasteIcon size={toolbarIconSize(20)} />
			</IconButton>
			<IconButton
				title="Clear annotations"
				onClick={() => props.dispatch("game.clear-annotations")}
			>
				<EraserIcon size={toolbarIconSize(20)} />
			</IconButton>
		</Toolbar>
	);
}
