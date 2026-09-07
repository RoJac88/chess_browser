import { commands as gen } from "../bindings";
import { fromResult } from "./error";
import type { DeepChecks, FileProperties } from "./types";

export function getFileProperties(path: string): Promise<FileProperties> {
	return fromResult(gen.getFileProperties(path), { silent: true }).then(
		(r) => r as FileProperties,
	);
}

/**
 * The O(database size) checks (exact compression stats, structural
 * integrity, source-file stats) that `getFileProperties` skips so the dialog
 * opens instantly.
 */
export function getDbDeepProperties(path: string): Promise<DeepChecks> {
	return fromResult(gen.getDbDeepProperties(path), { silent: true });
}

/**
 * The zstd level imports into this database use by default; `null` when the
 * database has no stored default (the built-in default of 3 applies).
 */
export function getCompressionLevel(path: string): Promise<number | null> {
	return fromResult(gen.getCompressionLevel(path), { silent: true });
}

/**
 * Stores (`level`) or resets (`null`) the database's default compression
 * level for imports. Returns the effective default afterwards.
 */
export function setCompressionLevel(
	path: string,
	level: number | null,
): Promise<number | null> {
	return fromResult(gen.setCompressionLevel(path, level), { silent: true });
}
