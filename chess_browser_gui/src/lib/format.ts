export function formatBytes(bytes: number): string {
	// Averages (e.g. bytes per game) arrive fractional; whole bytes only.
	const whole = Math.round(bytes);
	if (whole < 1024) return `${whole} B`;
	const units = ["KB", "MB", "GB", "TB"];
	let value = bytes;
	let unit = -1;
	do {
		value /= 1024;
		unit += 1;
	} while (value >= 1024 && unit < units.length - 1);
	return `${value.toFixed(value >= 100 ? 0 : 1)} ${units[unit]}`;
}

export function formatList(items: string[], limit = 2): string {
	if (items.length <= limit) return items.join(", ");
	return `${items.slice(0, limit).join(", ")} +${items.length - limit} more`;
}

/** "12.3 MB of 109 MB", or only the first part while the total is unknown. */
export function formatDownloadProgress(
	downloaded: number,
	total: number | null,
): string {
	const done = formatBytes(downloaded);
	return total ? `${done} of ${formatBytes(total)}` : done;
}

// Keep legacy `formatBytes` simple variant for utils re-export if needed
export function formatBytesSimple(bytes: number): string {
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

export function formatCount(n: number): string {
	return n.toLocaleString();
}

export function unique<T>(items: T[]): T[] {
	return [...new Set(items)];
}

export function clampInt(
	value: number,
	min: number,
	max: number,
	fallback: number,
): number {
	if (!Number.isFinite(value)) return fallback;
	return Math.max(min, Math.min(max, Math.trunc(value)));
}
