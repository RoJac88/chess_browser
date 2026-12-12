import { createSignal } from "solid-js";
import type { OpenDatabase } from "../../../commands";
import {
	extractError,
	pgnDeleteGames,
	pgnMatchingIds,
	setGamesDeleted,
} from "../../../commands";
import { showError, showInfo, showSuccess } from "../../../notify";
import { pluralize } from "../../../utils";
import type { useGameSelection } from "./useGameSelection";

/** Deleting and restoring games. CBDB deletes are soft (a metadata flag,
 * restorable); PGN deletes rewrite the file and go through a confirm
 * dialog. ChessBase databases are read-only. */
export function useGameDeletion(
	props: { database: OpenDatabase },
	selection: ReturnType<typeof useGameSelection>,
	refreshGames: () => Promise<void>,
) {
	/** PGN ids awaiting the permanent-delete confirmation. */
	const [deleteTarget, setDeleteTarget] = createSignal<number[] | null>(null);
	const [deleting, setDeleting] = createSignal(false);

	/** Toolbar delete: deletes, or restores when `restoreMode` is on. */
	const handleDelete = async () => {
		if (props.database.kind === "chessbase") return;
		if (props.database.kind === "pgn") {
			// PGN ids are dense file ordinals, so the selection itself is the
			// full delete set; all-matching mode resolves it server-side
			// (`selection` then holds exclusions).
			try {
				const ids = await selection.selectedIds((selector) =>
					pgnMatchingIds(props.database.path, selector),
				);
				if (ids.length === 0) return;
				setDeleteTarget(ids);
			} catch (e) {
				showError("Operation failed", extractError(e).message);
			}
			return;
		}

		const sel = selection.currentSelector();
		if (!sel) return;

		// Soft delete/restore is a single metadata UPDATE, so it applies
		// inline; the `games-changed` event refreshes the listing and
		// clears the selection.
		const doRestore = selection.restoreMode();
		setGamesDeleted(props.database.path, sel, !doRestore)
			.then((count) =>
				showSuccess(
					doRestore ? "Restored" : "Deleted",
					`${count} ${pluralize(count, "game")} ${doRestore ? "restored" : "deleted"}.`,
				),
			)
			.catch((e) => showError("Operation failed", extractError(e).message));
	};

	/** Delete key: only ever deletes. The toolbar button turns into an
	 * explicit Restore when the selection is already deleted; a key named
	 * Delete must not silently do the opposite. */
	const handleDeleteKey = () => {
		if (selection.restoreMode()) {
			showInfo(
				"Already deleted",
				"The selected games are already deleted. Use Restore in the toolbar to bring them back.",
			);
			return;
		}
		void handleDelete();
	};

	const handleConfirmDelete = async () => {
		const ids = deleteTarget();
		if (!ids || ids.length === 0) return;
		setDeleting(true);
		try {
			const count = await pgnDeleteGames(props.database.path, ids);
			setDeleteTarget(null);
			selection.clearSelection();
			await refreshGames();
			showSuccess(
				"Deleted",
				`${count} ${pluralize(count, "game")} deleted from the PGN file.`,
			);
		} catch (e) {
			showError("Delete failed", extractError(e).message);
			setDeleteTarget(null);
			await refreshGames();
		} finally {
			setDeleting(false);
		}
	};

	return {
		deleteTarget,
		deleting,
		closeDeleteDialog: () => setDeleteTarget(null),
		handleDelete,
		handleDeleteKey,
		handleConfirmDelete,
	};
}
