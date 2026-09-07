import type { ExplorerSortConfig, FsEntry } from "../commands";

export const DEFAULT_EXPLORER_SORT: ExplorerSortConfig = {
	sortBy: "type",
	direction: "asc",
};

export function validExplorerSort(value: unknown): value is ExplorerSortConfig {
	if (value == null || typeof value !== "object") return false;
	const sort = value as Record<string, unknown>;
	return (
		(sort.sortBy === "name" ||
			sort.sortBy === "type" ||
			sort.sortBy === "size" ||
			sort.sortBy === "mtime") &&
		(sort.direction === "asc" || sort.direction === "desc")
	);
}

const typeOrder: Record<FsEntry["entry_type"], number> = {
	database: 0,
	chessbase: 1,
	directory: 2,
	executable: 3,
	pgn_file: 4,
};

export function sortEntries<T extends FsEntry>(
	entries: T[],
	config: ExplorerSortConfig,
): T[] {
	const direction = config.direction === "asc" ? 1 : -1;

	return [...entries].sort((a, b) => {
		let result = 0;
		if (config.sortBy === "name") {
			result = a.name
				.toLocaleLowerCase()
				.localeCompare(b.name.toLocaleLowerCase());
		} else if (config.sortBy === "type") {
			result = typeOrder[a.entry_type] - typeOrder[b.entry_type];
		} else if (config.sortBy === "size") {
			result = (a.size_bytes ?? 0) - (b.size_bytes ?? 0);
		} else if (config.sortBy === "mtime") {
			result = (a.modifiedMs ?? 0) - (b.modifiedMs ?? 0);
		}
		if (result !== 0) return result * direction;
		return a.name.toLocaleLowerCase().localeCompare(b.name.toLocaleLowerCase());
	});
}

export function formatMtime(millis: number | null | undefined): string {
	if (millis == null) return "—";
	const d = new Date(millis);
	if (Number.isNaN(d.getTime())) return "—";
	const pad = (n: number) => String(n).padStart(2, "0");
	const yyyy = d.getFullYear();
	const mm = pad(d.getMonth() + 1);
	const dd = pad(d.getDate());
	const hh = pad(d.getHours());
	const min = pad(d.getMinutes());
	return `${yyyy}-${mm}-${dd} ${hh}:${min}`;
}
