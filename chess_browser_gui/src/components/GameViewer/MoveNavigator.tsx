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
			<IconButton
				disabled={!props.canGoBack}
				title="Go to start (ArrowUp)"
				onClick={() => props.dispatch("move.first")}
			>
				<BackwardStepIcon size={toolbarIconSize(16)} />
			</IconButton>
			<IconButton
				disabled={!props.canGoBack}
				title="Go back one move (ArrowLeft)"
				onClick={() => props.dispatch("move.back")}
			>
				<BackwardIcon size={toolbarIconSize(16)} />
			</IconButton>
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
			<IconButton
				disabled={!props.canGoForward}
				title="Advance one move (ArrowRight)"
				onClick={() => props.dispatch("move.advance")}
			>
				<ForwardIcon size={toolbarIconSize(16)} />
			</IconButton>
			<IconButton
				disabled={!props.canGoForward}
				title="Go to end (ArrowDown)"
				onClick={() => props.dispatch("move.last")}
			>
				<ForwardStepIcon size={toolbarIconSize(16)} />
			</IconButton>
		</div>
	);
}
