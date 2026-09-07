import { Board } from "solid-chessboard";
import type { BoardBehaviorConfig } from "../commands";

const INITIAL_FEN = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

interface SettingsBoardPreviewProps {
	boardBehavior?: BoardBehaviorConfig;
}

export function SettingsBoardPreview(props: SettingsBoardPreviewProps) {
	return (
		<div class="settings-board-preview">
			<Board
				config={{
					fen: INITIAL_FEN,
					orientation: "white",
					viewOnly: true,
					coordinates: props.boardBehavior?.showCoordinates ?? true,
					highlight: { lastMove: false, check: false },
					animation: { enabled: false },
					movable: { showDests: false },
					draggable: { enabled: false },
				}}
			/>
		</div>
	);
}
