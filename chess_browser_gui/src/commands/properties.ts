import { commands as gen } from "../bindings";
import { fromResult } from "./error";
import type { DeepChecks, FileProperties } from "./types";

export function getFileProperties(path: string): Promise<FileProperties> {
	return fromResult(gen.getFileProperties(path), { silent: true }).then(
		(r) => r as FileProperties,
	);
}

/**
 * The O(database size) checks (game record stats, structural
 * integrity, source-file stats) that `getFileProperties` skips so the dialog
 * opens instantly.
 */
export function getDbDeepProperties(path: string): Promise<DeepChecks> {
	return fromResult(gen.getDbDeepProperties(path), { silent: true });
}
