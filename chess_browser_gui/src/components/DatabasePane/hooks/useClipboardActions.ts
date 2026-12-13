import { type Accessor, createSignal } from "solid-js";
import type { IngestReport, OpenDatabase } from "../../../commands";
import {
	appendGamesToAppClipboard,
	clearAppClipboard,
	clipboardMoveGames,
	clipboardSystemList,
	copyGamesPgn,
	extractError,
	pasteFromClipboard,
	pgnMatchingIds,
	readClipboardText,
} from "../../../commands";
import { showError, showInfo, showSuccess } from "../../../notify";
import {
	createGameTransferTaskAuto,
	openTasksTab,
} from "../../../stores/tasksStore";
import { pluralize } from "../../../utils";
import type { ClipboardSource } from "../ClipboardSourceDialog";
import type { useGameSelection } from "./useGameSelection";

function showIngestReport(report: IngestReport) {
	const parts: string[] = [];
	if (report.gamesAdded > 0) parts.push(`${report.gamesAdded} added`);
	if (report.gamesRestored > 0) parts.push(`${report.gamesRestored} restored`);
	if (report.gamesSkipped > 0) parts.push(`${report.gamesSkipped} skipped`);
	if (report.errors.length > 0)
		parts.push(
			`${report.errors.length} error${report.errors.length !== 1 ? "s" : ""}`,
		);
	const summary = parts.length > 0 ? parts.join(", ") : "Nothing was pasted";
	if (report.errors.length > 0) {
		showError("Paste incomplete", `${summary}.`);
	} else {
		showSuccess("Paste complete", `${summary}.`);
	}
}

/** Copy, append and paste between this database and the system/app
 * clipboards. When the pane shows the app clipboard itself, copy and paste
 * become moves between the two clipboards, and the pane can be cleared. */
export function useClipboardActions(
	props: { database: OpenDatabase; isAppClipboard?: boolean },
	selection: ReturnType<typeof useGameSelection>,
	options: {
		totalCount: Accessor<number>;
		/** Closes a pending delete confirmation the move invalidated. */
		closeDeleteDialog: () => void;
	},
) {
	const [clipboardConflict, setClipboardConflict] = createSignal<{
		systemCount: number;
		appCount: number;
	} | null>(null);
	const [moving, setMoving] = createSignal(false);
	const [clearing, setClearing] = createSignal(false);
	const [appClearTarget, setAppClearTarget] = createSignal(false);

	const isPgn = () => props.database.kind === "pgn";
	const isChessbase = () => props.database.kind === "chessbase";
	const sourceFormat = () =>
		isChessbase() ? "chessbase" : isPgn() ? "pgn" : "chess_browser";

	const handleCopy = async () => {
		if (props.isAppClipboard) {
			await handleMoveToSystem();
			return;
		}
		const sel = selection.currentSelector();
		if (!sel) return;
		try {
			const result = await copyGamesPgn(
				props.database.path,
				sourceFormat(),
				sel,
			);
			if (result.count === 0) {
				showError("Nothing to copy", "No copyable games are selected.");
				return;
			}
			if (result.destination === "system") {
				showSuccess(
					"Copied",
					`${result.count} ${pluralize(result.count, "game")} copied to the clipboard.`,
				);
			} else {
				showSuccess(
					"Copied to app clipboard",
					`${result.count} ${pluralize(result.count, "game")} copied to the app clipboard, because the system clipboard could not hold them.`,
				);
			}
		} catch (e) {
			showError("Copy failed", extractError(e).message);
		}
	};

	const handleAppendToAppClipboard = async () => {
		const sel = selection.currentSelector();
		if (!sel) return;
		try {
			const count = await appendGamesToAppClipboard(
				props.database.path,
				sourceFormat(),
				sel,
			);
			if (count === 0) {
				showError("Nothing to append", "No appendable games are selected.");
				return;
			}
			showSuccess(
				"Appended to app clipboard",
				`${count} ${pluralize(count, "game")} appended to the app clipboard.`,
			);
		} catch (e) {
			showError("Append failed", extractError(e).message);
		}
	};

	const handleMoveToSystem = async () => {
		if (!props.isAppClipboard) return;
		let ids: number[];
		try {
			ids = await selection.selectedIds((selector) =>
				pgnMatchingIds(props.database.path, selector),
			);
		} catch (e) {
			showError("Operation failed", extractError(e).message);
			return;
		}
		if (ids.length === 0 || moving()) return;
		setMoving(true);
		try {
			const result = await clipboardMoveGames("app", ids);
			if (result.writeBackFailed) {
				showError(
					"Move incomplete",
					`${result.moved} ${pluralize(result.moved, "game")} could not be moved to the system clipboard, so they were left in the app clipboard.`,
				);
			} else {
				showSuccess(
					"Move",
					`${result.moved} ${pluralize(result.moved, "game")} moved to the system clipboard.`,
				);
			}
			selection.clearSelection();
			options.closeDeleteDialog();
		} catch (e) {
			showError("Move failed", extractError(e).message);
		} finally {
			setMoving(false);
		}
	};

	const handlePasteAllSystemToApp = async () => {
		if (!props.isAppClipboard || moving()) return;
		try {
			const system = await clipboardSystemList();
			const ids = system.games.map((g) => g.id);
			if (ids.length === 0) {
				showInfo(
					"Nothing to paste",
					"The system clipboard is empty – nothing to move to the app clipboard.",
				);
				return;
			}
			setMoving(true);
			const result = await clipboardMoveGames("system", ids);
			if (result.writeBackFailed) {
				showError(
					"Move incomplete",
					`${result.moved} ${pluralize(result.moved, "game")} copied to the app clipboard, but the system clipboard could not be rewritten. Nothing was lost.`,
				);
			} else {
				showSuccess(
					"Move",
					`${result.moved} ${pluralize(result.moved, "game")} moved to the app clipboard.`,
				);
			}
			selection.clearSelection();
			options.closeDeleteDialog();
		} catch (e) {
			showError("Move failed", extractError(e).message);
		} finally {
			setMoving(false);
		}
	};

	const handleClearAppClipboard = () => {
		if (!props.isAppClipboard) return;
		if (options.totalCount() === 0) return;
		setAppClearTarget(true);
	};

	const handleConfirmClearAppClipboard = async () => {
		if (!appClearTarget() || clearing()) return;
		setClearing(true);
		try {
			await clearAppClipboard();
			setAppClearTarget(false);
			selection.clearSelection();
			showSuccess("Cleared", "The app clipboard has been cleared.");
		} catch (e) {
			showError("Clear failed", extractError(e).message);
			setAppClearTarget(false);
		} finally {
			setClearing(false);
		}
	};

	const handlePaste = async () => {
		if (isChessbase()) return;
		if (props.isAppClipboard) {
			await handlePasteAllSystemToApp();
			return;
		}
		let osText: string;
		try {
			osText = await readClipboardText();
		} catch {
			osText = "";
		}
		try {
			const result = await pasteFromClipboard(
				props.database.path,
				isPgn() ? "pgn" : "chess_browser",
				osText,
			);
			if (result.status === "empty") {
				showError(
					"Nothing to paste",
					"Neither the system clipboard nor the app clipboard contains any PGN text.",
				);
				return;
			}
			if (result.status === "conflict") {
				const sources = result.sources!;
				setClipboardConflict({
					systemCount: sources.system.count,
					appCount: sources.app.count,
				});
				return;
			}
			if (result.report) {
				showIngestReport(result.report);
			}
		} catch (e) {
			showError("Paste failed", extractError(e).message);
		}
	};

	/** The user picked which clipboard(s) to paste from after a conflict. */
	const handlePasteSource = async (source: ClipboardSource) => {
		if (isChessbase()) return;
		const conflict = clipboardConflict()!;
		const system = {
			sourcePane: "system" as const,
			sourceName: "System clipboard",
			count: conflict.systemCount,
		};
		const app = {
			sourcePane: "app" as const,
			sourceName: "App clipboard",
			count: conflict.appCount,
		};
		const sources =
			source === "system" ? [system] : source === "app" ? [app] : [system, app];
		setClipboardConflict(null);
		createGameTransferTaskAuto(
			{
				sources: sources.map((source) => ({
					sourceKind: "clipboard" as const,
					sourcePath: "",
					sourcePane: source.sourcePane,
					sourceIds: [],
					allGames: true,
					selector: null,
					sourceName: source.sourceName,
				})),
				destinationKind: isPgn() ? "pgn" : "chess_browser",
				destinationPath: props.database.path,
				destinationPane: null,
				destinationName: props.database.name,
			},
			sources.reduce((sum, source) => sum + source.count, 0),
		)
			.then(() => openTasksTab())
			.catch((e) =>
				showError("Could not start import", extractError(e).message),
			);
	};

	return {
		clipboardConflict,
		closeClipboardConflict: () => setClipboardConflict(null),
		moving,
		clearing,
		appClearTarget,
		closeAppClearDialog: () => setAppClearTarget(false),
		handleCopy,
		handleAppendToAppClipboard,
		handleMoveToSystem,
		handleClearAppClipboard,
		handleConfirmClearAppClipboard,
		handlePaste,
		handlePasteSource,
	};
}
