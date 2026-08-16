import { Chessground } from "@lichess-org/chessground";
import { createEffect, onCleanup, onMount } from "solid-js";
import "@lichess-org/chessground/assets/chessground.base.css";

const INITIAL_FEN =
	"rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

interface SettingsBoardPreviewProps {
	refreshKey: number;
}

export function SettingsBoardPreview(props: SettingsBoardPreviewProps) {
	let boardEl!: HTMLDivElement;
	let api: ReturnType<typeof Chessground> | null = null;

	onMount(() => {
		api = Chessground(boardEl, {
			fen: INITIAL_FEN,
			orientation: "white",
			viewOnly: true,
			coordinates: true,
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
		api?.redrawAll();
	});

	return <div class="settings-board-preview" ref={boardEl} />;
}
