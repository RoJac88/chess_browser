import { commands as gen } from "../bindings";
import { fromResult } from "./error";
import type {
	EntryMoveReport,
	EntryOperationReport,
	FavoriteEntry,
	FsEntry,
	PinnedFolderEntry,
} from "./types";

export function listDirectory(path: string): Promise<FsEntry[]> {
	return fromResult(gen.listDirectory(path), { silent: true });
}

/** Classifies a single filesystem path (existence + entry type). */
export function entryInfo(path: string): Promise<FsEntry> {
	return fromResult(gen.entryInfo(path), { silent: true });
}

export function getDefaultDirectory(): Promise<string> {
	return fromResult(gen.getDefaultDirectory());
}

export function createDatabase(
	parentPath: string,
	name: string,
): Promise<FsEntry> {
	return fromResult(gen.createDatabase(parentPath, name), { silent: true });
}

export function createPgnDatabase(
	parentPath: string,
	name: string,
): Promise<FsEntry> {
	return fromResult(gen.createPgnDatabase(parentPath, name), { silent: true });
}

export function createFolder(
	parentPath: string,
	name: string,
): Promise<FsEntry> {
	return fromResult(gen.createFolder(parentPath, name), { silent: true });
}

export function renameEntry(path: string, newName: string): Promise<FsEntry> {
	return fromResult(gen.renameEntry(path, newName), { silent: true });
}

export function trashEntries(paths: string[]): Promise<EntryOperationReport> {
	return fromResult(gen.trashEntries(paths), { silent: true });
}

export function deleteEntries(paths: string[]): Promise<EntryOperationReport> {
	return fromResult(gen.deleteEntries(paths), { silent: true });
}

export function moveEntries(
	paths: string[],
	destinationDir: string,
): Promise<EntryMoveReport> {
	return fromResult(gen.moveEntries(paths, destinationDir), { silent: true });
}

export function resolveFavorites(paths: string[]): Promise<FavoriteEntry[]> {
	// The backend never sends size fields for favorites; the cast only
	// reconciles the TS view with the FsEntry-based row contract the
	// explorer renders (missing keys read as undefined, as before).
	return fromResult(gen.resolveFavorites(paths)).then(
		(r) => r as unknown as FavoriteEntry[],
	);
}

export function resolvePinnedFolders(
	paths: string[],
): Promise<PinnedFolderEntry[]> {
	return fromResult(gen.resolvePinnedFolders(paths));
}
