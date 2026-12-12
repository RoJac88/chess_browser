import { createSignal } from "solid-js";
import type { OpenDatabase } from "../../../commands";
import {
	type GameTransferPayload,
	readGameTransfer,
} from "../../../gameTransfer";
import {
	isExternalFileDrop,
	runExternalDropTask,
	snapshotExternalDrop,
} from "../../../lib/externalDrop";
import { runGameTransferTask } from "../../../lib/gameTransferTasks";
import type { useGameSelection } from "./useGameSelection";

function kindFromPath(path: string): "pgn" | "chess_browser" {
	return path.toLowerCase().endsWith(".pgn") ? "pgn" : "chess_browser";
}

function nameFromPath(path: string): string {
	return path.split(/[\\/]/).pop() ?? path;
}

/** Moving games in and out of the database: drag sources and drop
 * targets (other panes and external files), the import picker and the
 * export-selection picker. One transfer starts at a time per pane. */
export function useGameTransfers(
	props: { database: OpenDatabase },
	selection: ReturnType<typeof useGameSelection>,
) {
	const [importPickerOpen, setImportPickerOpen] = createSignal(false);
	const [exportPickerOpen, setExportPickerOpen] = createSignal(false);
	const [transferPending, setTransferPending] = createSignal(false);

	const isPgn = () => props.database.kind === "pgn";
	const isChessbase = () => props.database.kind === "chessbase";
	const ownKind = () => (isPgn() ? "pgn" : "chess_browser");

	/** Guards so overlapping drops/imports start a single task. */
	const pendingGuard = {
		begin: () => {
			if (transferPending()) return false;
			setTransferPending(true);
			return true;
		},
		end: () => setTransferPending(false),
	};

	/** Drag payload describing the current selection. */
	const transferSource = (): GameTransferPayload => {
		const all = selection.allMatching();
		return {
			version: 1,
			sources: [
				{
					sourceKind: isChessbase()
						? "chessbase"
						: isPgn()
							? "pgn"
							: "chess_browser",
					sourcePath: props.database.path,
					sourcePane: null,
					sourceIds: all ? [] : [...selection.selection()],
					allGames: !!all,
					selector: all
						? { kind: "allMatching", filter: all.filterSnapshot }
						: null,
					sourceName: props.database.name,
					count: all ? selection.selectedCount() : selection.selection().size,
				},
			],
		};
	};

	const handleGameDrop = async (e: DragEvent) => {
		if (isChessbase()) return;
		const source = readGameTransfer(e);
		if (source) {
			if (
				source.sources.some(
					(s) =>
						s.sourcePath === props.database.path && s.sourceKind === ownKind(),
				)
			)
				return;
			e.preventDefault();
			await runGameTransferTask({
				sources: source.sources,
				destinationKind: ownKind(),
				destinationPath: props.database.path,
				destinationPane: null,
				destinationName: props.database.name,
				...pendingGuard,
			});
			return;
		}
		if (isExternalFileDrop(e)) {
			e.preventDefault();
			await runExternalDropTask(snapshotExternalDrop(e), {
				destination: {
					kind: ownKind(),
					path: props.database.path,
					pane: null,
					name: props.database.name,
				},
				selfPath: props.database.path,
				...pendingGuard,
			});
		}
	};

	const handleImportPick = async (paths: string[]) => {
		if (isChessbase()) return;
		setImportPickerOpen(false);
		if (paths.length === 0) return;
		if (transferPending()) return;
		const sources = paths
			.filter(
				(p) => !(p === props.database.path && kindFromPath(p) === ownKind()),
			)
			.map((p) => ({
				sourceKind: kindFromPath(p),
				sourcePath: p,
				sourcePane: null,
				sourceIds: [] as number[],
				allGames: true,
				selector: null,
				sourceName: nameFromPath(p),
			}));
		if (sources.length === 0) return;
		await runGameTransferTask({
			sources,
			destinationKind: ownKind(),
			destinationPath: props.database.path,
			destinationPane: null,
			destinationName: props.database.name,
			...pendingGuard,
		});
	};

	const handleExportPick = async (destPath: string) => {
		setExportPickerOpen(false);
		if (!selection.currentSelector()) return;
		const destKind = kindFromPath(destPath);
		if (destPath === props.database.path && destKind === ownKind()) return;
		await runGameTransferTask({
			sources: [transferSource().sources[0]],
			destinationKind: destKind,
			destinationPath: destPath,
			destinationPane: null,
			destinationName: nameFromPath(destPath),
			errorTitle: "Export unavailable",
		});
	};

	return {
		importPickerOpen,
		exportPickerOpen,
		openImportPicker: () => setImportPickerOpen(true),
		closeImportPicker: () => setImportPickerOpen(false),
		openExportPicker: () => setExportPickerOpen(true),
		closeExportPicker: () => setExportPickerOpen(false),
		transferSource,
		handleGameDrop,
		handleImportPick,
		handleExportPick,
	};
}
