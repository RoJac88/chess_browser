import { type Accessor, createSignal } from "solid-js";
import type { FsEntry } from "../../commands";
import {
	createDatabase,
	createFolder,
	createMaintenanceTask,
	createPgnDatabase,
	deleteEntries,
	extractError,
	moveEntries,
	renameEntry,
	trashEntries,
} from "../../commands";
import { emitDatabasesChanged } from "../../fsEvents";
import { showError, showSuccess } from "../../notify";
import { openTasksTab } from "../../stores/tasksStore";
import { pluralize } from "../../utils";
import { isGameEntry } from "./gameEntry";
import type { useExplorerBookmarks } from "./useExplorerBookmarks";
import type { useExplorerListing } from "./useExplorerListing";

/**
 * Filesystem operations started from the explorer and the dialog state
 * that drives them: create database / PGN / folder, rename, delete (trash
 * first, permanent delete as a confirmed fallback), move, and purging
 * soft-deleted games. Every change is broadcast via `databases-changed` so
 * panes holding the affected databases follow or close.
 */
export function useExplorerFileOps(deps: {
	listing: ReturnType<typeof useExplorerListing>;
	bookmarks: ReturnType<typeof useExplorerBookmarks>;
	isDbBusy: (path: string) => boolean;
	currentSelection: Accessor<FsEntry[]>;
	selectIndex: (index: number) => void;
	closeMenus: () => void;
}) {
	const { listing, bookmarks } = deps;
	const [newDbOpen, setNewDbOpen] = createSignal(false);
	const [newPgnOpen, setNewPgnOpen] = createSignal(false);
	const [newFolderOpen, setNewFolderOpen] = createSignal(false);
	const [purgeTarget, setPurgeTarget] = createSignal<FsEntry | null>(null);
	const [renameTarget, setRenameTarget] = createSignal<FsEntry | null>(null);
	const [deleteConfirm, setDeleteConfirm] = createSignal<{
		paths: string[];
		labels: string[];
	} | null>(null);
	const [deleting, setDeleting] = createSignal(false);

	/** Blocks destructive filesystem operations on busy databases. */
	const busyAmong = (paths: string[]): string | null => {
		for (const path of paths) {
			if (deps.isDbBusy(path)) return path;
		}
		return null;
	};

	const selectPath = (path: string) => {
		const idx = listing.indexOfPath(path);
		if (idx >= 0) deps.selectIndex(idx);
	};

	const selectCreated = (match: (entry: FsEntry) => boolean) => {
		const idx = listing.entries().findIndex(match);
		if (idx >= 0) deps.selectIndex(idx);
	};

	const handleCreateDatabase = async (name: string) => {
		await createDatabase(listing.currentPath(), name);
		setNewDbOpen(false);
		await listing.reload();
		selectCreated((e) => e.name === name && e.entry_type === "database");
	};

	const handleCreatePgnDatabase = async (name: string) => {
		const entry = await createPgnDatabase(listing.currentPath(), name);
		setNewPgnOpen(false);
		await listing.reload();
		selectCreated((e) => e.path === entry.path);
	};

	const handleCreateFolder = async (name: string) => {
		await createFolder(listing.currentPath(), name);
		setNewFolderOpen(false);
		await listing.reload();
		selectCreated((e) => e.name === name && e.entry_type === "directory");
	};

	const handleRenameSubmit = async (newName: string) => {
		const target = renameTarget();
		if (!target) return;
		if (deps.isDbBusy(target.path)) {
			showError(
				"Database is busy",
				`${target.name} has a background task running. Wait for it to finish first.`,
			);
			return;
		}
		const renamed = await renameEntry(target.path, newName);
		setRenameTarget(null);
		void emitDatabasesChanged({
			deletedPaths: [],
			renamedPaths: [{ from: target.path, to: renamed.path }],
		});
		// Remap pins before reloading so the renamed folder stays deduped
		// from the main listing when it is pinned.
		await bookmarks.renamePinned(target.path, renamed.path);
		await listing.reload();
		selectPath(renamed.path);
		await bookmarks.renameFavorite(target.path, renamed.path);
	};

	const handleDelete = async (targets?: FsEntry[]) => {
		const selected = targets ?? deps.currentSelection();
		if (selected.length === 0) return;
		deps.closeMenus();
		const paths = selected.map((item) => item.path);
		const busyPath = busyAmong(paths);
		if (busyPath != null) {
			const busyName =
				selected.find((item) => item.path === busyPath)?.name ?? busyPath;
			showError(
				"Database is busy",
				`${busyName} has a background task running. Wait for it to finish before deleting.`,
			);
			return;
		}
		try {
			const report = await trashEntries(paths);
			if (report.succeeded.length > 0) {
				void emitDatabasesChanged({
					deletedPaths: selected
						.filter(
							(item) =>
								isGameEntry(item) && report.succeeded.includes(item.path),
						)
						.map((item) => item.path),
					renamedPaths: [],
				});
				await listing.reload();
				await bookmarks.pruneRemoved(report.succeeded);
				showSuccess(
					"Moved to trash",
					`Moved ${report.succeeded.length} ${pluralize(report.succeeded.length, "item")} to the trash.`,
				);
			}
			const blocked = report.failed.filter((failure) =>
				failure.message.includes("not empty"),
			);
			const rest = report.failed.filter(
				(failure) => !failure.message.includes("not empty"),
			);
			if (blocked.length > 0) {
				showError(
					"Folder is not empty",
					blocked.map((failure) => failure.message).join("\n"),
				);
			}
			if (rest.length > 0) {
				// The trash is unavailable or refused these entries; fall back to
				// an explicit permanent-deletion confirmation.
				const failedLabels = selected
					.filter((item) => rest.some((failure) => failure.path === item.path))
					.map((item) => item.name);
				setDeleteConfirm({
					paths: rest.map((failure) => failure.path),
					labels: failedLabels,
				});
			}
		} catch (e) {
			showError("Delete failed", extractError(e).message);
		}
	};

	const confirmPermanentDelete = async () => {
		const pending = deleteConfirm();
		if (!pending || deleting()) return;
		setDeleting(true);
		try {
			const report = await deleteEntries(pending.paths);
			setDeleting(false);
			setDeleteConfirm(null);
			if (report.failed.length > 0) {
				showError(
					"Delete failed",
					report.failed.map((failure) => failure.message).join("\n"),
				);
			}
			if (report.succeeded.length > 0) {
				// Consumers only react to paths they hold open, which are always
				// chess databases, so the raw succeeded paths are sufficient here.
				void emitDatabasesChanged({
					deletedPaths: report.succeeded,
					renamedPaths: [],
				});
				await listing.reload();
				await bookmarks.pruneRemoved(report.succeeded);
				showSuccess(
					"Deleted",
					`Permanently deleted ${report.succeeded.length} ${pluralize(report.succeeded.length, "item")}.`,
				);
			}
		} catch (e) {
			setDeleting(false);
			showError("Delete failed", extractError(e).message);
		}
	};

	const performMove = async (paths: string[], destinationDir: string) => {
		const busyPath = busyAmong(paths);
		if (busyPath != null) {
			showError(
				"Database is busy",
				"A background task is using a moved database. Wait for it to finish first.",
			);
			return;
		}
		try {
			const report = await moveEntries(paths, destinationDir);
			await listing.reload();
			if (report.moved.length > 0) {
				selectPath(report.moved[0].path);
				const failedSet = new Set(report.failed.map((failure) => failure.path));
				const movedSources = paths.filter((path) => !failedSet.has(path));
				await bookmarks.followMove(movedSources, destinationDir);
				const renamedPaths = report.moved.map((moved) => {
					const base = moved.path.substring(moved.path.lastIndexOf("/") + 1);
					const from =
						movedSources.find(
							(source) =>
								source.substring(source.lastIndexOf("/") + 1) === base,
						) ?? moved.path;
					return { from, to: moved.path };
				});
				void emitDatabasesChanged({ deletedPaths: [], renamedPaths });
				showSuccess(
					"Moved",
					`Moved ${report.moved.length} ${pluralize(report.moved.length, "item")}.`,
				);
			}
			if (report.failed.length > 0) {
				showError(
					"Move incomplete",
					report.failed.map((failure) => failure.message).join("\n"),
				);
			}
		} catch (e) {
			showError("Move failed", extractError(e).message);
		}
	};

	const handlePurgeConfirm = () => {
		const target = purgeTarget();
		if (!target) return;
		void createMaintenanceTask("purge", target.path)
			.then(() => openTasksTab())
			.catch((e) =>
				showError("Could not start purge", extractError(e).message),
			);
		setPurgeTarget(null);
	};

	return {
		newDbOpen,
		setNewDbOpen,
		newPgnOpen,
		setNewPgnOpen,
		newFolderOpen,
		setNewFolderOpen,
		purgeTarget,
		setPurgeTarget,
		renameTarget,
		setRenameTarget,
		deleteConfirm,
		closeDeleteConfirm: () => setDeleteConfirm(null),
		deleting,
		handleCreateDatabase,
		handleCreatePgnDatabase,
		handleCreateFolder,
		handleRenameSubmit,
		handleDelete,
		confirmPermanentDelete,
		performMove,
		handlePurgeConfirm,
	};
}
