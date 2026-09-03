import type { BookPositionStats } from "../commands";

/**
 * Per-window cache of opening-book statistics, keyed by database path and
 * canonical FEN. Moving back and forth through a game must not re-scan the
 * reference database for positions it already answered. Entries are
 * invalidated per database path by `games-changed` events (imports, edits,
 * rebuilds) and evicted LRU-style once the cache outgrows its cap.
 */

/** Bounded by memory: one entry is a handful of small rows. */
const MAX_ENTRIES = 64;

const cache = new Map<string, BookPositionStats>();

function cacheKey(path: string, fen: string): string {
	return `${path}\u{1f}${fen}`;
}

export function cachedBookStats(
	path: string,
	fen: string,
): BookPositionStats | null {
	const key = cacheKey(path, fen);
	const hit = cache.get(key);
	if (hit === undefined) return null;
	// Refresh recency: Map iteration is insertion-ordered.
	cache.delete(key);
	cache.set(key, hit);
	return hit;
}

export function storeBookStats(
	path: string,
	fen: string,
	stats: BookPositionStats,
): void {
	const key = cacheKey(path, fen);
	cache.delete(key);
	cache.set(key, stats);
	while (cache.size > MAX_ENTRIES) {
		const oldest = cache.keys().next();
		if (oldest.done) break;
		cache.delete(oldest.value);
	}
}

/** Drops every cached position for one database (edits, imports, rebuilds). */
export function dropBookStatsForPath(path: string): void {
	for (const key of cache.keys()) {
		if (key.startsWith(`${path}\u{1f}`)) {
			cache.delete(key);
		}
	}
}
