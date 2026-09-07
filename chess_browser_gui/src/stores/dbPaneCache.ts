import type { GameRecord } from "../commands";

/**
 * Per-database snapshots of the pane data that survives switching between
 * databases in a window. Switching away unmounts `DatabasePane`, so without
 * this store every return trip replayed the full load pipeline (validity
 * probe, page-0 query with COUNT, and previously the players/events
 * aggregations).
 *
 * A snapshot holds only cheap-to-keep data: fetched game pages (bounded by
 * the pane's own page eviction) and the total count. Player and event lists
 * are deliberately NOT cached here; they are memoized on the Rust side
 * (`entity_cache`), which every window shares.
 *
 * Snapshots live per webview window: standalone database windows do not
 * share memory with the main window.
 */

export interface PaneSnapshot {
	/** Filter+sort fingerprint the cached pages were fetched under. */
	fingerprint: string;
	totalCount: number;
	pages: Map<number, GameRecord[]>;
	/**
	 * True once real backend data has filled the snapshot at least once.
	 * Freshly adopted snapshots are unfilled so their first visit shows the
	 * ordinary loading spinner instead of an empty instant table.
	 */
	filled: boolean;
}

/** How many recently used databases keep a snapshot. */
const MAX_CACHED_DATABASES = 4;

const snapshots = new Map<string, PaneSnapshot>();

function touch(path: string): void {
	const snapshot = snapshots.get(path);
	if (!snapshot) return;
	snapshots.delete(path);
	snapshots.set(path, snapshot);
}

/**
 * Canonical JSON of the query inputs a snapshot's pages belong to. Object
 * keys are sorted because filters are built incrementally and insertion
 * order would otherwise split one logical filter across two snapshots.
 */
export function gamesFingerprint(
	filter: unknown,
	sort: { column: string; direction: string },
): string {
	const stable = (value: unknown): unknown => {
		if (Array.isArray(value)) return value.map(stable);
		if (value && typeof value === "object") {
			return Object.fromEntries(
				Object.entries(value as Record<string, unknown>)
					.sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0))
					.map(([key, entry]) => [key, stable(entry)]),
			);
		}
		return value;
	};
	return JSON.stringify([stable(filter), stable(sort)]);
}

/**
 * Returns the snapshot for `path` when it was filled under `fingerprint`,
 * without adopting it. Used to decide whether a switch-back can render
 * instantly before the pane commits to a specific snapshot.
 */
export function peekSnapshot(
	path: string,
	fingerprint: string,
): PaneSnapshot | null {
	const snapshot = snapshots.get(path);
	return snapshot && snapshot.fingerprint === fingerprint ? snapshot : null;
}

/**
 * Adopts (or creates) the active snapshot for `path` under `fingerprint`.
 * The pane then uses `snapshot.pages` as its live page cache, so ordinary
 * fetching/eviction keeps the shared snapshot fresh until the fingerprint
 * changes or the snapshot is dropped.
 */
export function adoptSnapshot(path: string, fingerprint: string): PaneSnapshot {
	const existing = snapshots.get(path);
	if (existing && existing.fingerprint === fingerprint) {
		touch(path);
		return existing;
	}
	const fresh: PaneSnapshot = {
		fingerprint,
		totalCount: 0,
		pages: new Map<number, GameRecord[]>(),
		filled: false,
	};
	snapshots.set(path, fresh);
	while (snapshots.size > MAX_CACHED_DATABASES) {
		const oldest = snapshots.keys().next();
		if (oldest.done || oldest.value === path) break;
		snapshots.delete(oldest.value);
	}
	return fresh;
}

/** Forgets everything known about `path` (deleted, renamed, or moved). */
export function dropSnapshot(path: string): void {
	snapshots.delete(path);
}

export interface PaneCacheStats {
	/** True when the snapshot holds anything worth clearing. */
	present: boolean;
	pages: number;
	rows: number;
	estimatedBytes: number;
}

/**
 * Rough heap footprint of one cached row: string field bytes plus a fixed
 * allowance for object headers, numbers, and per-string metadata. Mirrors
 * the Rust-side estimator's intent; surfaced with a "~" in the UI.
 */
function estimateRecordBytes(record: GameRecord): number {
	return (
		record.white.length +
		record.black.length +
		record.event.length +
		record.site.length +
		record.date.length +
		record.round.length +
		record.result.length +
		96
	);
}

/**
 * What this window currently keeps for `path`. Cheap enough to call during
 * render; the properties dialog recomputes it after clears via a version
 * signal.
 */
export function peekCacheStats(path: string): PaneCacheStats {
	const snapshot = snapshots.get(path);
	if (!snapshot) {
		return { present: false, pages: 0, rows: 0, estimatedBytes: 0 };
	}
	let rows = 0;
	let estimatedBytes = 0;
	for (const page of snapshot.pages.values()) {
		rows += page.length;
		for (const record of page) estimatedBytes += estimateRecordBytes(record);
	}
	return {
		present: rows > 0 || snapshot.totalCount > 0,
		pages: snapshot.pages.size,
		rows,
		estimatedBytes,
	};
}
