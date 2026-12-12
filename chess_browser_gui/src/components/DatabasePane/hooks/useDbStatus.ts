import { createEffect, createSignal } from "solid-js";
import { events as backendEvents } from "../../../bindings";
import type { OpenDatabase } from "../../../commands";
import {
	createDatabase,
	createMaintenanceTask,
	extractError,
	getFileProperties,
	listDirectory,
} from "../../../commands";
import { useTauriEvent } from "../../../lib/composables";
import { runGameTransferTask } from "../../../lib/gameTransferTasks";
import { showError } from "../../../notify";
import { isActiveStatus, openTasksTab } from "../../../stores/tasksStore";

/** State behind the status banners that are not about loading: index
 * rebuild progress, the outdated-CBDB warning with its upgrade task, and
 * converting a read-only ChessBase database into a CBDB. */
export function useDbStatus(props: {
	database: OpenDatabase;
	onClose: () => void;
	onConvertSuccess?: (db: OpenDatabase) => void;
}) {
	const [rebuildProgress, setRebuildProgress] = createSignal<{
		done: number;
		total: number;
	} | null>(null);
	const [isOldCbdb, setIsOldCbdb] = createSignal(false);

	useTauriEvent(backendEvents.indexRebuildProgress, (progress) => {
		if (progress.path === props.database.path) {
			setRebuildProgress({
				done: progress.gamesDone,
				total: progress.gamesTotal,
			});
		}
	});
	useTauriEvent(backendEvents.indexRebuildFinished, (progress) => {
		if (progress.path === props.database.path) setRebuildProgress(null);
	});

	/** Banner for old cbdb format – danger variant to match cbh warning. */
	createEffect(() => {
		const path = props.database.path;
		const kind = props.database.kind;
		if (kind === "pgn" || kind === "chessbase") {
			setIsOldCbdb(false);
			return;
		}
		// Only cbdb databases have a format version; fetch properties.
		void getFileProperties(path)
			.then((props_) => {
				if (props.database.path !== path) return;
				setIsOldCbdb(props_.formatVersion !== null && !props_.formatCurrent);
			})
			.catch(() => {
				if (props.database.path !== path) return;
				setIsOldCbdb(false);
			});
	});

	useTauriEvent(backendEvents.taskUpdated, (task) => {
		if (task.targetPath !== props.database.path) return;
		if (task.kind !== "migrate") return;
		if (isActiveStatus(task.status)) return;
		void getFileProperties(props.database.path)
			.then((p) => setIsOldCbdb(p.formatVersion !== null && !p.formatCurrent))
			.catch(() => {});
	});

	const migrate = () => {
		createMaintenanceTask("migrate", props.database.path)
			.then(() => openTasksTab())
			.catch((e) =>
				showError("Could not start upgrade", extractError(e).message),
			);
	};

	const convertToCbdb = async () => {
		if (props.database.kind !== "chessbase") return;
		const cbhPath = props.database.path;
		const lastSlash = Math.max(
			cbhPath.lastIndexOf("/"),
			cbhPath.lastIndexOf("\\"),
		);
		const parent = lastSlash >= 0 ? cbhPath.slice(0, lastSlash) : ".";
		const fileName = lastSlash >= 0 ? cbhPath.slice(lastSlash + 1) : cbhPath;
		const stem = fileName.replace(/\.cbh$/i, "");
		const destName = stem;
		const destPath = `${parent}/${destName}.cbdb`;
		const barePath = `${parent}/${destName}`;

		// Check bare and .cbdb directories exist (files without ext do not block)
		try {
			const entries = await listDirectory(parent);
			const hasBareDir = entries.some(
				(e) =>
					e.path === barePath &&
					(e.entry_type === "directory" || e.entry_type === "database"),
			);
			const hasCbdbDir = entries.some(
				(e) => e.path === destPath && e.entry_type === "database",
			);
			// Also check if destPath exists as file (should not happen, but treat as exists)
			const hasDest = entries.some((e) => e.path === destPath);
			if (hasBareDir || hasCbdbDir || hasDest) {
				showError(
					"Convert failed",
					`A directory named "${destName}" or "${destName}.cbdb" already exists in "${parent}".`,
				);
				return;
			}
		} catch {
			// If listing fails, fall through to createDatabase which will report exists
		}

		try {
			await createDatabase(parent, destName);
		} catch (e) {
			showError("Convert failed", extractError(e).message);
			return;
		}

		// Switch to the new CBDB (frontend exclusive)
		const newDb: OpenDatabase = {
			path: destPath,
			name: destName,
			kind: "chess_browser",
		};
		props.onConvertSuccess?.(newDb);
		if (!props.onConvertSuccess) {
			// Fallback: close current and rely on parent to handle via event
			props.onClose();
		}

		// Create import task CBH -> CBDB, same as drag onto CBDB
		await runGameTransferTask({
			sources: [
				{
					sourceKind: "chessbase",
					sourcePath: cbhPath,
					sourcePane: null,
					sourceIds: [],
					allGames: true,
					sourceName: props.database.name,
				},
			],
			destinationKind: "chess_browser",
			destinationPath: destPath,
			destinationPane: null,
			destinationName: destName,
			errorTitle: "Import failed",
			notice: false,
		});
	};

	return {
		rebuildProgress,
		isOldCbdb,
		dismissOldCbdb: () => setIsOldCbdb(false),
		migrate,
		convertToCbdb,
	};
}
