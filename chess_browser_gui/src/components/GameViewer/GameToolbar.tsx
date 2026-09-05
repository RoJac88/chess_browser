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
import { ToolbarButton } from "../ui/ToolbarButton";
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
			<ToolbarButton
				dispatch={props.dispatch}
				action="game.edit-metadata"
				icon={EditIcon}
				title={
					readOnly()
						? "ChessBase databases are read-only"
						: "Edit game metadata"
				}
				disabled={props.isSaving || readOnly()}
				iconSize={20}
			/>
			<ToolbarButton
				dispatch={props.dispatch}
				action="game.set-position"
				icon={BoardEditorIcon}
				title="Set up position (F4)"
				ariaLabel="Set up position"
				iconSize={20}
			/>
			<ToolbarButton
				dispatch={props.dispatch}
				action="game.undo"
				icon={UndoIcon}
				title="Undo (Ctrl+Z)"
				disabled={!store.canUndo()}
				iconSize={20}
			/>
			<ToolbarButton
				dispatch={props.dispatch}
				action="game.redo"
				icon={RedoIcon}
				title="Redo (Ctrl+Shift+Z)"
				disabled={!store.canRedo()}
				iconSize={20}
			/>
			<ToolbarButton
				dispatch={props.dispatch}
				action="game.copy"
				icon={CopyIcon}
				title="Copy game (Ctrl+C)"
				iconSize={20}
			/>
			<ToolbarButton
				dispatch={props.dispatch}
				action="game.paste"
				icon={PasteIcon}
				title="Paste game or position (Ctrl+V)"
				iconSize={20}
			/>
			<ToolbarButton
				dispatch={props.dispatch}
				action="game.clear-annotations"
				icon={EraserIcon}
				title="Clear annotations"
				iconSize={20}
			/>
		</Toolbar>
	);
}
