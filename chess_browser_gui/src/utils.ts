import type { GameRecord, SortState } from "./types";

export function parentPath(path: string): string {
	const normalized = normalizeExplorerPath(path);
	if (normalized === "/") return "/";
	if (/^[A-Za-z]:\/$/.test(normalized)) return normalized;
	const slash = normalized.lastIndexOf("/");
	if (slash < 0) return "/";
	if (slash === 0) return "/";
	if (slash === 2 && /^[A-Za-z]:/.test(normalized))
		return normalized.slice(0, 3);
	if (normalized.startsWith("//") && slash === normalized.indexOf("/", 2)) {
		return normalized;
	}
	return normalized.slice(0, slash) || "/";
}

/** Normalize user and filesystem paths for the explorer's display format. */
export function normalizeExplorerPath(path: string): string {
	const normalized = path.trim().replace(/\\/g, "/");
	if (!normalized) return "/";
	const isUnc = normalized.startsWith("//");
	const collapsed = isUnc
		? `//${normalized.slice(2).replace(/\/{2,}/g, "/")}`
		: normalized.replace(/\/{2,}/g, "/");
	if (collapsed === "/") return "/";
	if (/^[A-Za-z]:$/.test(collapsed)) return `${collapsed}/`;
	if (/^[A-Za-z]:\/$/.test(collapsed) || collapsed === "//") return collapsed;
	return collapsed.replace(/\/+$/, "");
}

export function hashString(s: string): string {
	let h = 0x811c9dc5;
	for (let i = 0; i < s.length; i++) {
		h ^= s.charCodeAt(i);
		h = Math.imul(h, 0x01000193);
	}
	return (h >>> 0).toString(36);
}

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

function saveNumber(key: string, value: number | null): void {
	try {
		if (value == null) localStorage.removeItem(key);
		else localStorage.setItem(key, String(value));
	} catch {}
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

export function saveSidebarWidth(width: number): void {
	saveNumber("chessBrowser.sidebarWidth", width);
}

export function loadSidebarWidthPercent(): number | null {
	return loadNumber("chessBrowser.sidebarWidthPercent");
}

export function saveSidebarWidthPercent(percent: number): void {
	saveNumber("chessBrowser.sidebarWidthPercent", percent);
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

export function saveMovesWidth(width: number): void {
	saveNumber("chessBrowser.movesWidth", width);
}

export function loadMovesWidthPercent(): number | null {
	return loadNumber("chessBrowser.movesWidthPercent");
}

export function saveMovesWidthPercent(width: number): void {
	saveNumber("chessBrowser.movesWidthPercent", width);
}

export type ViewerSideTab = "notation" | "book" | "training";

export function loadViewerSideTab(): ViewerSideTab {
	const v = loadString("chessBrowser.viewerSideTab");
	return v === "book" ? "book" : v === "training" ? "training" : "notation";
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

// Capitalize first letter for display
export function capitalize(str: string): string {
	return str.charAt(0).toUpperCase() + str.slice(1);
}

export function pluralize(
	count: number,
	singular: string,
	plural = `${singular}s`,
): string {
	return count === 1 ? singular : plural;
}

export function formatBytes(bytes: number): string {
	if (bytes < 1024) return `${bytes} B`;
	const units = ["KB", "MB", "GB", "TB"];
	let value = bytes;
	let unit = -1;
	do {
		value /= 1024;
		unit += 1;
	} while (value >= 1024 && unit < units.length - 1);
	return `${value.toFixed(1)} ${units[unit]}`;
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
