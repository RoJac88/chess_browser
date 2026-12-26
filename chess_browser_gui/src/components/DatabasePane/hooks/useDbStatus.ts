import { createEffect, createSignal } from "solid-js";
import { events as backendEvents } from "../../../bindings";
import type { OpenDatabase } from "../../../commands";
import {
	createDatabase,
	createMaintenanceTask,
	extractError,
	getFileProperties,
	listDirectory,
	openingsReady,
} from "../../../commands";
import { useTauriEvent } from "../../../lib/composables";
import { runGameTransferTask } from "../../../lib/gameTransferTasks";
import { showError } from "../../../notify";
import {
	isActiveStatus,
	openTasksTab,
	useTasks,
} from "../../../stores/tasksStore";

/** State behind the status banners that are not about loading: index
 * rebuild progress, the outdated-CBDB warning with its upgrade task,
 * classifying the openings of games stored before opening names, and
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
	const [openingsMissing, setOpeningsMissing] = createSignal(false);
	const tasks = useTasks();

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

	/** Asks whether every game has its opening; PGN and ChessBase files
	 * always do. */
	const refreshOpenings = (path: string) => {
		void openingsReady(path)
			.then((ready) => {
				if (props.database.path === path) setOpeningsMissing(!ready);
			})
			.catch(() => {
				if (props.database.path === path) setOpeningsMissing(false);
			});
	};

	createEffect(() => {
		const path = props.database.path;
		if (props.database.kind !== "chess_browser") {
			setOpeningsMissing(false);
			return;
		}
		refreshOpenings(path);
	});

	useTauriEvent(backendEvents.taskUpdated, (task) => {
		if (task.targetPath !== props.database.path) return;
		if (isActiveStatus(task.status)) return;
		if (task.kind === "classify-openings") {
			refreshOpenings(props.database.path);
			return;
		}
		if (task.kind !== "migrate") return;
		void getFileProperties(props.database.path)
			.then((p) => setIsOldCbdb(p.formatVersion !== null && !p.formatCurrent))
			.catch(() => {});
	});

	/** The running `classify-openings` task on this database, from any
	 * window. */
	const classifyTask = () =>
		tasks
			.tasks()
			.find(
				(task) =>
					task.targetPath === props.database.path &&
					task.kind === "classify-openings" &&
					isActiveStatus(task.status),
			);

	const classifyOpenings = () => {
		createMaintenanceTask("classify-openings", props.database.path).catch((e) =>
			showError("Could not classify openings", extractError(e).message),
		);
	};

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
		openingsMissing,
		dismissOpeningsMissing: () => setOpeningsMissing(false),
		classifyOpenings,
		classifyProgress: () => {
			const task = classifyTask();
			return task ? (task.progress?.message ?? "Classifying openings…") : null;
		},
		convertToCbdb,
	};
}
