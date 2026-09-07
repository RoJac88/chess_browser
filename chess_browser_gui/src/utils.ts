import type { GameRecord } from "./commands";
import type { SortState } from "./lib/composables";

export { capitalize, formatBytes, pluralize, unique } from "./lib/format";
export {
	basename,
	clampPercent,
	displayNameFromPath,
	hashString,
	normalizeExplorerPath,
	parentPath,
} from "./lib/path";
export { pathsMatch, plyToMoveNumber } from "./lib/ply";

const COLUMN_WIDTHS_KEY = "chessBrowser.columnWidths";

export function loadColumnWidths(): Record<string, number> {
	try {
		const raw = localStorage.getItem(COLUMN_WIDTHS_KEY);
		if (!raw) return {};
		const parsed = JSON.parse(raw) as Record<string, unknown>;
		const result: Record<string, number> = {};
		for (const [key, value] of Object.entries(parsed)) {
			if (typeof value === "number" && Number.isFinite(value))
				result[key] = value;
		}
		return result;
	} catch {
		return {};
	}
}

export function saveColumnWidths(widths: Record<string, number>): void {
	try {
		localStorage.setItem(COLUMN_WIDTHS_KEY, JSON.stringify(widths));
	} catch {
		// ignore storage failures
	}
}

const COLUMN_ORDER_KEY = "chessBrowser.columnOrder";

export function loadColumnOrder(): string[] | null {
	try {
		const raw = localStorage.getItem(COLUMN_ORDER_KEY);
		if (!raw) return null;
		const parsed = JSON.parse(raw) as unknown;
		if (Array.isArray(parsed) && parsed.every((v) => typeof v === "string")) {
			return parsed;
		}
		return null;
	} catch {
		return null;
	}
}

export function saveColumnOrder(order: string[]): void {
	try {
		localStorage.setItem(COLUMN_ORDER_KEY, JSON.stringify(order));
	} catch {
		// ignore storage failures
	}
}

function loadNumber(key: string): number | null {
	try {
		const raw = localStorage.getItem(key);
		if (raw == null) return null;
		const n = Number(raw);
		return Number.isFinite(n) ? n : null;
	} catch {
		return null;
	}
}

function loadString(key: string): string | null {
	try {
		return localStorage.getItem(key);
	} catch {
		return null;
	}
}

function saveString(key: string, value: string | null): void {
	try {
		if (value == null) localStorage.removeItem(key);
		else localStorage.setItem(key, value);
	} catch {}
}

export function loadSidebarWidth(): number | null {
	return loadNumber("chessBrowser.sidebarWidth");
}

export function loadLastOpenedDir(): string | null {
	return loadString("chessBrowser.lastOpenedDir");
}

export function saveLastOpenedDir(dir: string): void {
	saveString("chessBrowser.lastOpenedDir", dir);
}

export function loadDefaultSortColumn(): string | null {
	return loadString("chessBrowser.defaultSortColumn");
}

export function saveDefaultSortColumn(column: string): void {
	saveString("chessBrowser.defaultSortColumn", column);
}

export function loadDefaultSortDirection(): "asc" | "desc" | null {
	const v = loadString("chessBrowser.defaultSortDirection");
	return v === "asc" || v === "desc" ? v : null;
}

export function saveDefaultSortDirection(direction: "asc" | "desc"): void {
	saveString("chessBrowser.defaultSortDirection", direction);
}

export function loadGameWindowSize(): { width: number; height: number } | null {
	const w = loadNumber("chessBrowser.gameWindowWidth");
	const h = loadNumber("chessBrowser.gameWindowHeight");
	if (w != null && h != null) return { width: w, height: h };
	return null;
}

export function loadActiveTab(): string | null {
	return loadString("chessBrowser.activeTab");
}

export function saveActiveTab(tab: string): void {
	saveString("chessBrowser.activeTab", tab);
}

export function loadClipboardPane(): string | null {
	return loadString("chessBrowser.clipboardPane");
}

export function saveClipboardPane(pane: string): void {
	saveString("chessBrowser.clipboardPane", pane);
}

export function loadMovesWidth(): number | null {
	return loadNumber("chessBrowser.movesWidth");
}

export type ViewerSideTab = "notation" | "games" | "book" | "training";

export function loadViewerSideTab(): ViewerSideTab {
	const v = loadString("chessBrowser.viewerSideTab");
	return v === "book"
		? "book"
		: v === "games"
			? "games"
			: v === "training"
				? "training"
				: "notation";
}

export function saveViewerSideTab(tab: ViewerSideTab): void {
	saveString("chessBrowser.viewerSideTab", tab);
}

export interface ColumnDefault {
	key: string;
	visible?: boolean;
	width?: number;
}

export function applyColumnDefaults<
	T extends { key: string; visible: boolean; width: number },
>(columns: T[], overrides: ColumnDefault[]): T[] {
	const byKey = new Map(overrides.map((o) => [o.key, o]));
	return columns.map((col) => {
		const override = byKey.get(col.key);
		if (!override) return col;
		return {
			...col,
			visible: override.visible ?? col.visible,
			width: override.width ?? col.width,
		};
	});
}

export function sortGames(games: GameRecord[], sort: SortState): GameRecord[] {
	return games.slice().sort((a, b) => {
		const aVal = a[sort.column];
		const bVal = b[sort.column];
		let cmp = 0;
		const numeric =
			typeof aVal === "number" ||
			typeof bVal === "number" ||
			(aVal == null && bVal == null);
		if (numeric) cmp = ((aVal ?? 0) as number) - ((bVal ?? 0) as number);
		else if (typeof aVal === "string" && typeof bVal === "string")
			cmp = aVal.localeCompare(bVal);
		else cmp = String(aVal).localeCompare(String(bVal));
		return sort.direction === "asc" ? cmp : -cmp;
	});
}
