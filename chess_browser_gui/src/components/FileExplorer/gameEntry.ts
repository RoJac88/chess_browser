import type { FsEntry } from "../../commands";

/** Entries the game-oriented actions (select-all, range-select, delete,
 * copy) treat as game sources. */
export function isGameEntry(entry: FsEntry): boolean {
	return (
		entry.entry_type === "database" ||
		entry.entry_type === "pgn_file" ||
		entry.entry_type === "chessbase"
	);
}
