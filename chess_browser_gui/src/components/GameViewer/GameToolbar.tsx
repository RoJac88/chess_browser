import type { ActionId } from "../../actions";
import { useGameStore } from "../../stores/gameStore";
import { toolbarIconSize } from "../../uiPreferences";
import {
	AnalyzeIcon,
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
	/** An engine analysis holds the game read-only. */
	isAnalyzing?: boolean;
	/** No engine is configured: the analyze button explains why it is off. */
	noEngine?: boolean;
}

export function GameToolbar(props: GameToolbarProps) {
	const store = useGameStore();
	const readOnly = () => !!props.isReadOnly;
	const analyzing = () => !!props.isAnalyzing;
	const lockedTitle = "Read-only while the engine analysis runs";
	return (
		<Toolbar class="game-toolbar">
			<IconButton
				disabled={props.isSaving || readOnly() || analyzing()}
				title={
					readOnly()
						? "ChessBase databases are read-only — copy the game to a writable database to edit"
						: analyzing()
							? lockedTitle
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
				disabled={props.isSaving || readOnly() || analyzing()}
				iconSize={20}
			/>
			<ToolbarButton
				dispatch={props.dispatch}
				action="game.set-position"
				icon={BoardEditorIcon}
				title="Set up position (F4)"
				ariaLabel="Set up position"
				disabled={analyzing()}
				iconSize={20}
			/>
			<ToolbarButton
				dispatch={props.dispatch}
				action="game.undo"
				icon={UndoIcon}
				title="Undo (Ctrl+Z)"
				disabled={!store.canUndo() || analyzing()}
				iconSize={20}
			/>
			<ToolbarButton
				dispatch={props.dispatch}
				action="game.redo"
				icon={RedoIcon}
				title="Redo (Ctrl+Shift+Z)"
				disabled={!store.canRedo() || analyzing()}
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
				disabled={analyzing()}
				iconSize={20}
			/>
			<ToolbarButton
				dispatch={props.dispatch}
				action="game.clear-annotations"
				icon={EraserIcon}
				title="Clear annotations"
				disabled={analyzing()}
				iconSize={20}
			/>
			<IconButton
				disabled={analyzing() || !!props.noEngine}
				active={analyzing()}
				title={
					props.noEngine
						? "Add a UCI engine in Settings → Engines to analyze games"
						: analyzing()
							? "Engine analysis in progress"
							: "Analyze game with engine (Ctrl+Shift+A)"
				}
				aria-label="Analyze game with engine"
				onClick={() => props.dispatch("game.analyze")}
			>
				{analyzing() ? (
					<span
						role="status"
						class="spinner spinner--mini"
						aria-label="Analyzing game"
					/>
				) : (
					<AnalyzeIcon size={toolbarIconSize(20)} />
				)}
			</IconButton>
		</Toolbar>
	);
}
