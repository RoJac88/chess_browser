import { createSignal } from "solid-js";
import { useAction } from "../../../actions";
import { events } from "../../../bindings";
import type { GameTagsView } from "../../../commands";
import {
	clipboardCreateGame,
	clipboardSaveGame,
	createGame,
	extractError,
	pgnCreateGame,
	pgnSaveGame,
	saveGame,
	treeToAnnotations,
} from "../../../commands";
import { useTauriEvent } from "../../../lib/composables";
import { showError, showSuccess } from "../../../notify";
import type { GameStoreValue } from "../../../stores/gameStore";
import { refreshWindowTitle } from "./windowTitle";

/** Saving and the save dialog. Throws plain `{code, message}` errors that
 * `SaveGameDialog` renders via `extractError`; the ChessBase read-only and
 * source-gone guards live here so every save path shares them. */
export function useGamePersistence(
	props: {
		dbPath: string;
		gameId?: number;
		format?: "chess_browser" | "pgn" | "chessbase" | "clipboard";
		pane?: "system" | "app";
		mode?: "view" | "new";
	},
	gameStore: GameStoreValue,
	evalWriter: {
		setSuppressAutoEvalWrites: (value: boolean) => void;
		replayEngineInfo: () => void;
	},
	options: { shortcutsAllowed: () => boolean },
) {
	/**
	 * Set when the database backing this game is deleted, moved, or renamed
	 * elsewhere. Viewing and editing keep working, but persisting changes to
	 * the old source path is blocked with a clear error.
	 */
	const [sourceGone, setSourceGone] = createSignal<"deleted" | "moved" | null>(
		null,
	);
	useTauriEvent(events.databasesChanged, (payload) => {
		if (props.format === "clipboard") return;
		if (payload.deletedPaths.includes(props.dbPath)) {
			setSourceGone("deleted");
			return;
		}
		if (payload.renamedPaths.some((entry) => entry.from === props.dbPath)) {
			setSourceGone("moved");
		}
	});

	const [showSaveDialog, setShowSaveDialog] = createSignal(false);
	const [isSaving, setIsSaving] = createSignal(false);

	const gameId = () => props.gameId ?? 0;

	const saveDbLabel = () =>
		props.format === "clipboard"
			? `Clipboard (${props.pane === "app" ? "App clipboard" : "System clipboard"})`
			: props.dbPath;

	function openSaveDialog() {
		if (gameStore.locked()) return;
		evalWriter.setSuppressAutoEvalWrites(true);
		setShowSaveDialog(true);
	}

	function closeSaveDialog() {
		evalWriter.setSuppressAutoEvalWrites(false);
		setShowSaveDialog(false);
		evalWriter.replayEngineInfo();
	}

	function isPersistedGame() {
		return props.mode !== "new" || gameStore.createdId() !== null;
	}

	async function persistGame(tags: GameTagsView): Promise<void> {
		const data = gameStore.gameData();
		if (!data) return;
		const gone = sourceGone();
		if (gone && props.format !== "clipboard") {
			throw {
				code: "source_gone",
				message:
					gone === "deleted"
						? "The database containing this game was deleted."
						: "The database containing this game was moved or renamed.",
			};
		}
		const isPgn = props.format === "pgn";
		const isChessbase = props.format === "chessbase";
		if (isChessbase) {
			showError(
				"Read-only database",
				"ChessBase databases are read-only — changes cannot be saved. Copy the game to a writable database or the clipboard to edit it.",
			);
			throw { code: "read_only", message: "ChessBase databases are read-only" };
		}
		const isClipboard = props.format === "clipboard";
		const annotations = await treeToAnnotations(
			data.initial_comment,
			data.initial_tags,
			data.tree,
		);
		const existingId = gameStore.createdId();
		if (props.mode === "new" && existingId === null) {
			const id = isClipboard
				? await clipboardCreateGame(
						props.pane ?? "system",
						data.initial_fen,
						data.initial_comment,
						data.initial_tags,
						annotations.moves,
						tags,
					)
				: isPgn
					? await pgnCreateGame(
							props.dbPath,
							data.initial_fen,
							data.initial_comment,
							data.initial_tags,
							annotations.moves,
							tags,
						)
					: await createGame(
							props.dbPath,
							data.initial_fen,
							data.initial_comment,
							data.initial_tags,
							annotations.moves,
							tags,
						);
			gameStore.setCreatedId(id);
		} else {
			const id = existingId ?? gameId();
			if (isClipboard) {
				const result = await clipboardSaveGame(
					props.pane ?? "system",
					id,
					data.initial_fen,
					data.initial_comment,
					data.initial_tags,
					annotations.moves,
					tags,
				);
				if (result.writeBackFailed) {
					showError(
						"Saved to app clipboard",
						"The system clipboard could not be rewritten, so the game was preserved in the app clipboard.",
					);
				}
			} else {
				const save = isPgn ? pgnSaveGame : saveGame;
				await save(
					props.dbPath,
					id,
					data.initial_fen,
					data.initial_comment,
					data.initial_tags,
					annotations.moves,
					tags,
				);
			}
		}
	}

	async function handleSave(tags: GameTagsView): Promise<void> {
		if (isSaving()) return;
		setIsSaving(true);
		try {
			await persistGame(tags);
		} finally {
			setIsSaving(false);
		}
	}

	function handleSaved(tags: GameTagsView) {
		const id = gameStore.createdId() ?? gameId();
		const current = gameStore.gameData();
		if (!current) return;
		gameStore.pushHistory();
		const saved = { ...current, tags };
		gameStore.setGameData(saved);
		gameStore.setSavedSnapshot(gameStore.editableGameSnapshot(saved));
		void refreshWindowTitle(tags, id);
		showSuccess("Game saved", `Game #${id} saved successfully.`);
	}

	async function handleDirectSave() {
		if (isSaving()) return;
		const data = gameStore.gameData();
		if (!data) return;
		try {
			await handleSave(data.tags);
			handleSaved(data.tags);
		} catch (e) {
			showError("Save failed", extractError(e).message);
		}
	}

	function handleToolbarSave() {
		// Read-only while an engine analysis runs (a database batch may be
		// writing this very game).
		if (gameStore.locked()) return;
		if (isPersistedGame()) {
			void handleDirectSave();
		} else {
			openSaveDialog();
		}
	}

	useAction({
		id: "game.save",
		when: () =>
			options.shortcutsAllowed() && !!gameStore.gameData() && !isSaving(),
		run: handleToolbarSave,
	});
	useAction({ id: "game.edit-metadata", run: openSaveDialog });

	return {
		sourceGone,
		showSaveDialog,
		isSaving,
		saveDbLabel,
		isPersistedGame,
		openSaveDialog,
		closeSaveDialog,
		handleSave,
		handleSaved,
	};
}

export type GamePersistence = ReturnType<typeof useGamePersistence>;
