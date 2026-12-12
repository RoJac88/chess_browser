import { type Accessor, createSignal } from "solid-js";
import type { FsEntry } from "../../commands";
import {
	readFileMovePaths,
	readGameTransfer,
	setFileMove,
	setGameTransfer as setTransferPayload,
} from "../../gameTransfer";
import {
	isExternalFileDrop,
	resolveDropPathsOrNotify,
	runExternalDropTask,
	snapshotExternalDrop,
} from "../../lib/externalDrop";
import { runGameTransferTask } from "../../lib/gameTransferTasks";
import { isGameEntry } from "./gameEntry";

/**
 * Drag and drop in the explorer and favorites. Entries drag as a file move
 * (dropped on a folder) and, for game files, as a whole-database game
 * transfer (dropped on a database or into a pane). Dropping games or
 * external files on a database imports them; on a folder, moves them.
 */
export function useExplorerDragDrop(deps: {
	entries: Accessor<FsEntry[]>;
	selectedIndices: Accessor<ReadonlySet<number>>;
	performMove: (paths: string[], destinationDir: string) => Promise<void>;
}) {
	const [dragOverPath, setDragOverPath] = createSignal<string | null>(null);
	const [draggingPath, setDraggingPath] = createSignal<string | null>(null);
	const [transferPending, setTransferPending] = createSignal(false);

	/** Guards so overlapping drops start a single transfer task. */
	const pendingGuard = {
		begin: () => {
			if (transferPending()) return false;
			setTransferPending(true);
			return true;
		},
		end: () => setTransferPending(false),
	};

	/** The dragged entry, or the whole multi-selection when it includes it. */
	const dragSelection = (entry: FsEntry): FsEntry[] => {
		const multi = deps.selectedIndices();
		if (multi.size > 0) {
			const selectedEntries = [...multi]
				.map((index) => deps.entries()[index])
				.filter((item): item is FsEntry => item != null && isGameEntry(item));
			return selectedEntries.some((item) => item.path === entry.path)
				? selectedEntries
				: [entry];
		}
		return [entry];
	};

	const handleDragStart = (entry: FsEntry, e: DragEvent) => {
		const dragged = dragSelection(entry);
		if (dragged.length === 0) return;
		setDraggingPath(entry.path);
		setFileMove(
			e,
			dragged.map((item) => item.path),
		);
		const transferable = dragged.filter(isGameEntry);
		if (transferable.length === 0) return;
		setTransferPayload(e, {
			version: 1,
			sources: transferable.map((item) => ({
				sourceKind:
					item.entry_type === "pgn_file"
						? "pgn"
						: item.entry_type === "chessbase"
							? "chessbase"
							: "chess_browser",
				sourcePath: item.path,
				sourcePane: null,
				sourceIds: [],
				allGames: true,
				sourceName: item.name,
				count: 0,
			})),
		});
	};

	const handleDragEnd = (entry: FsEntry, _e: DragEvent) => {
		if (draggingPath() === entry.path) setDraggingPath(null);
	};

	const handleDragEnter = (entry: FsEntry, _e: DragEvent) => {
		if (
			entry.entry_type === "database" ||
			entry.entry_type === "pgn_file" ||
			entry.entry_type === "chessbase" ||
			entry.entry_type === "directory"
		) {
			setDragOverPath(entry.path);
		}
	};

	const handleDragLeave = (_entry: FsEntry, _e: DragEvent) => {
		setDragOverPath(null);
	};

	const handleDrop = async (entry: FsEntry, e: DragEvent) => {
		setDragOverPath(null);
		if (entry.entry_type === "directory") {
			const movePaths = readFileMovePaths(e);
			if (movePaths) {
				e.preventDefault();
				await deps.performMove(movePaths, entry.path);
				return;
			}
			if (isExternalFileDrop(e)) {
				e.preventDefault();
				const paths = await resolveDropPathsOrNotify(snapshotExternalDrop(e));
				if (!paths || paths.length === 0) return;
				await deps.performMove(paths, entry.path);
			}
			return;
		}
		const destinationKind =
			entry.entry_type === "database"
				? "chess_browser"
				: entry.entry_type === "pgn_file"
					? "pgn"
					: null;
		const gameSource = readGameTransfer(e);
		if (gameSource && destinationKind) {
			e.preventDefault();
			// A drop onto the dragged entry itself would re-import a file into
			// itself; ignore such sources and bail when nothing else remains.
			const sources = gameSource.sources.filter(
				(source) => source.sourcePath !== entry.path,
			);
			if (sources.length === 0) return;
			await runGameTransferTask({
				sources,
				destinationKind,
				destinationPath: entry.path,
				destinationPane: null,
				destinationName: entry.name,
				...pendingGuard,
			});
			return;
		}
		if (destinationKind && isExternalFileDrop(e)) {
			e.preventDefault();
			await runExternalDropTask(snapshotExternalDrop(e), {
				destination: {
					kind: destinationKind,
					path: entry.path,
					pane: null,
					name: entry.name,
				},
				selfPath: entry.path,
				...pendingGuard,
			});
		}
	};

	return {
		dragOverPath,
		draggingPath,
		handleDragStart,
		handleDragEnd,
		handleDragEnter,
		handleDragLeave,
		handleDrop,
	};
}
