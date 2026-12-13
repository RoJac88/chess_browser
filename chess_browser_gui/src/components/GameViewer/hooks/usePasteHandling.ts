import { createSignal } from "solid-js";
import { useAction } from "../../../actions";
import type {
	PasteConflict,
	PasteMode,
	PositionInfoDto,
} from "../../../commands";
import {
	applyPasteGame,
	extractError,
	positionInfo,
	readClipboardText,
	treeToAnnotations,
} from "../../../commands";
import { looksLikeFen } from "../../../lib/chess/fen";
import { showError, showInfo, showSuccess } from "../../../notify";
import type { GameStoreValue } from "../../../stores/gameStore";
import { refreshWindowTitle } from "./windowTitle";

/** Paste flows: PGN from the system clipboard (with conflict resolution)
 * and pasted FENs (same effect as the set-position dialog, with a
 * destructive warning when the game already has moves). */
export function usePasteHandling(
	props: {
		gameId?: number;
	},
	gameStore: GameStoreValue,
	options: {
		shortcutsAllowed: () => boolean;
		applyInitialPosition: (info: PositionInfoDto) => void;
	},
) {
	const [pendingPaste, setPendingPaste] = createSignal<{
		pgn: string;
		conflict: PasteConflict;
	} | null>(null);
	/** Set while the destructive warning for a pasted FEN is shown. */
	const [pendingPastePosition, setPendingPastePosition] =
		createSignal<PositionInfoDto | null>(null);

	const gameId = () => props.gameId ?? 0;

	async function handlePasteGame() {
		const data = gameStore.gameData();
		if (!data) return;
		let pgn: string;
		try {
			pgn = await readClipboardText();
		} catch {
			return;
		}
		const trimmed = pgn.trim();
		if (!trimmed) {
			showInfo("Paste game", "The clipboard is empty.");
			return;
		}
		if (looksLikeFen(trimmed)) {
			await handlePastePosition(trimmed);
			return;
		}
		await applyPaste(trimmed, "auto");
	}

	/** Pasted FEN: same effect as confirming the "Set up position" dialog
	 * with this FEN. Undo restores the previous state. */
	async function handlePastePosition(fen: string) {
		const data = gameStore.gameData();
		if (!data) return;
		let info: PositionInfoDto;
		try {
			// Validates the FEN (shakmaty rejects illegal positions) and
			// provides the tree-root data for applying it.
			info = await positionInfo(fen);
		} catch (e) {
			showError("Paste position", extractError(e).message);
			return;
		}
		if (data.tree.children.length > 0) {
			// Destructive: the game has moves that a new starting position
			// would erase; ask before applying (same warning as the
			// "Set up position" dialog).
			setPendingPastePosition(info);
			return;
		}
		options.applyInitialPosition(info);
	}

	function confirmPastePosition() {
		const info = pendingPastePosition();
		if (!info) return;
		setPendingPastePosition(null);
		options.applyInitialPosition(info);
	}

	function cancelPastePosition() {
		setPendingPastePosition(null);
	}

	async function applyPaste(pgn: string, mode: PasteMode): Promise<void> {
		const data = gameStore.gameData();
		if (!data) return;
		const annotations = await treeToAnnotations(
			data.initial_comment,
			data.initial_tags,
			data.tree,
		);
		let outcome: Awaited<ReturnType<typeof applyPasteGame>>;
		try {
			outcome = await applyPasteGame({
				gameId: gameId(),
				initialFen: data.initial_fen,
				initialComment: data.initial_comment,
				initialTags: data.initial_tags,
				annotations: annotations.moves,
				tags: data.tags,
				pgn,
				mode,
			});
		} catch {
			return;
		}

		// The game may have been locked (engine analysis) while the paste
		// round-tripped through the backend.
		if (gameStore.locked()) return;
		if (outcome.kind === "applied") {
			gameStore.pushHistory();
			gameStore.setGameData(structuredClone(outcome.data));
			gameStore.setCurrentPath([]);
			void refreshWindowTitle(outcome.data.tags, outcome.data.game_id);
			showSuccess("Paste game", "Pasted game applied.");
			return;
		}

		setPendingPaste({ pgn, conflict: outcome });
	}

	async function confirmPasteAsMainline() {
		const pending = pendingPaste();
		if (!pending) return;
		setPendingPaste(null);
		await applyPaste(pending.pgn, "mainline");
	}

	async function confirmPasteAsVariation() {
		const pending = pendingPaste();
		if (!pending) return;
		setPendingPaste(null);
		await applyPaste(pending.pgn, "variation");
	}

	function cancelPasteDialog() {
		setPendingPaste(null);
	}

	useAction({
		id: "game.paste",
		when: options.shortcutsAllowed,
		run: () => void handlePasteGame(),
	});

	return {
		pendingPaste,
		pendingPastePosition,
		handlePasteGame,
		confirmPasteAsMainline,
		confirmPasteAsVariation,
		cancelPasteDialog,
		confirmPastePosition,
		cancelPastePosition,
	};
}

export type PasteHandling = ReturnType<typeof usePasteHandling>;
