import { createSignal } from "solid-js";
import { useAction } from "../../../actions";
import type { PositionInfoDto } from "../../../commands";
import type { GameStoreValue } from "../../../stores/gameStore";

/** "Set up position" flow: replaces the game's starting position and
 * erases all moves. `applyInitialPosition` is shared with FEN pasting. */
export function usePositionSetup(
	gameStore: GameStoreValue,
	options: {
		shortcutsAllowed: () => boolean;
		bumpBoardReset: () => void;
	},
) {
	const [showSetPositionDialog, setShowSetPositionDialog] = createSignal(false);

	/** "Set up position": replaces the game's starting position and erases
	 * all moves. Undo restores the previous state (full GameViewData
	 * snapshot). */
	function handleSetPosition(info: PositionInfoDto) {
		if (!gameStore.gameData()) return;
		setShowSetPositionDialog(false);
		applyInitialPosition(info);
	}

	/** Applies a validated position as the game's starting position,
	 * erasing all moves. Shared by the "Set up position" dialog and
	 * pasting a FEN. */
	function applyInitialPosition(info: PositionInfoDto) {
		const data = gameStore.gameData();
		if (!data) return;
		if (info.fen === data.initial_fen && data.tree.children.length === 0) {
			// Nothing would change (same position, no moves to erase).
			return;
		}
		gameStore.setInitialPosition(info.fen, info);
		options.bumpBoardReset();
	}

	useAction({
		id: "game.set-position",
		when: () =>
			options.shortcutsAllowed() &&
			!!gameStore.gameData() &&
			!gameStore.locked(),
		run: () => setShowSetPositionDialog(true),
	});

	return {
		showSetPositionDialog,
		setShowSetPositionDialog,
		handleSetPosition,
		applyInitialPosition,
	};
}

export type PositionSetup = ReturnType<typeof usePositionSetup>;
