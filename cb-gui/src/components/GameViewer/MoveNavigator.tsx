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
	onGoToStart: () => void;
	onGoBack: () => void;
	onPlayPause: () => void;
	onGoForward: () => void;
	onGoToEnd: () => void;
	canGoBack: boolean;
	canGoForward: boolean;
	isPlaying: boolean;
}

export function MoveNavigator(props: MoveNavigatorProps) {
	return (
		<div class="move-navigator">
			<IconButton
				disabled={!props.canGoBack}
				title="Go to start (↑)"
				onClick={props.onGoToStart}
			>
				<BackwardStepIcon size={toolbarIconSize(16)} />
			</IconButton>
			<IconButton
				disabled={!props.canGoBack}
				title="Go back one move (←)"
				onClick={props.onGoBack}
			>
				<BackwardIcon size={toolbarIconSize(16)} />
			</IconButton>
			<IconButton
				disabled={!props.canGoForward && !props.isPlaying}
				title={props.isPlaying ? "Pause" : "Play"}
				onClick={props.onPlayPause}
			>
				{props.isPlaying ? (
					<PauseIcon size={toolbarIconSize(16)} />
				) : (
					<PlayIcon size={toolbarIconSize(16)} />
				)}
			</IconButton>
			<IconButton
				disabled={!props.canGoForward}
				title="Advance one move (→)"
				onClick={props.onGoForward}
			>
				<ForwardIcon size={toolbarIconSize(16)} />
			</IconButton>
			<IconButton
				disabled={!props.canGoForward}
				title="Go to end (↓)"
				onClick={props.onGoToEnd}
			>
				<ForwardStepIcon size={toolbarIconSize(16)} />
			</IconButton>
		</div>
	);
}
