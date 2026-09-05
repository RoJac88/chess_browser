import type { ActionId } from "../../actions";
import { toolbarIconSize } from "../../uiPreferences";
import {
	BackwardIcon,
	BackwardStepIcon,
	ForwardIcon,
	ForwardStepIcon,
	PauseIcon,
	PlayIcon,
} from "../icons";
import { IconButton } from "../ui/IconButton";
import { ToolbarButton } from "../ui/ToolbarButton";
import "./MoveNavigator.css";

interface MoveNavigatorProps {
	dispatch: (id: ActionId) => void;
	canGoBack: boolean;
	canGoForward: boolean;
	isPlaying: boolean;
}

export function MoveNavigator(props: MoveNavigatorProps) {
	return (
		<div class="move-navigator">
			<ToolbarButton
				dispatch={props.dispatch}
				action="move.first"
				icon={BackwardStepIcon}
				title="Go to start (ArrowUp)"
				disabled={!props.canGoBack}
				iconSize={16}
			/>
			<ToolbarButton
				dispatch={props.dispatch}
				action="move.back"
				icon={BackwardIcon}
				title="Go back one move (ArrowLeft)"
				disabled={!props.canGoBack}
				iconSize={16}
			/>
			<IconButton
				disabled={!props.canGoForward && !props.isPlaying}
				title={props.isPlaying ? "Pause" : "Play"}
				onClick={() => props.dispatch("game.play-pause")}
			>
				{props.isPlaying ? (
					<PauseIcon size={toolbarIconSize(16)} />
				) : (
					<PlayIcon size={toolbarIconSize(16)} />
				)}
			</IconButton>
			<ToolbarButton
				dispatch={props.dispatch}
				action="move.advance"
				icon={ForwardIcon}
				title="Advance one move (ArrowRight)"
				disabled={!props.canGoForward}
				iconSize={16}
			/>
			<ToolbarButton
				dispatch={props.dispatch}
				action="move.last"
				icon={ForwardStepIcon}
				title="Go to end (ArrowDown)"
				disabled={!props.canGoForward}
				iconSize={16}
			/>
		</div>
	);
}
