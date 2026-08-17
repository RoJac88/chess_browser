import { Chessground } from "@lichess-org/chessground";
import { createEffect, onCleanup, onMount } from "solid-js";
import type { BoardBehaviorConfig } from "../types";
import "@lichess-org/chessground/assets/chessground.base.css";

const INITIAL_FEN =
	"rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

interface SettingsBoardPreviewProps {
	refreshKey: number;
	boardBehavior?: BoardBehaviorConfig;
}

export function SettingsBoardPreview(props: SettingsBoardPreviewProps) {
	let boardEl!: HTMLDivElement;
	let api: ReturnType<typeof Chessground> | null = null;

	onMount(() => {
		api = Chessground(boardEl, {
			fen: INITIAL_FEN,
			orientation: "white",
			viewOnly: true,
			coordinates: props.boardBehavior?.showCoordinates ?? true,
			highlight: {
				lastMove: false,
				check: false,
			},
		});

		onCleanup(() => {
			api?.destroy();
			api = null;
		});
	});

	createEffect(() => {
		props.refreshKey;
		const coords = props.boardBehavior?.showCoordinates ?? true;
		api?.set({ coordinates: coords });
		api?.redrawAll();
	});

	return <div class="settings-board-preview" ref={boardEl} />;
}
