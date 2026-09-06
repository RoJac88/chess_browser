/** Central path helpers — replaces `utils.parentPath/normalizeExplorerPath` + `fsEvents.displayNameFromPath` + ad-hoc `split(/[\\/]/).pop()` (6 sites). */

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

export function basename(path: string): string {
	return path.split(/[\\/]/).pop() ?? path;
}

export function displayNameFromPath(path: string): string {
	return basename(path).replace(/\.cbdb$/i, "");
}

/**
 * File-explorer icon type for a registered import source, derived from the
 * path extension alone — source paths are never stat'd.
 */
export function sourceEntryType(
	path: string,
): "pgn_file" | "database" | "chessbase" {
	const lower = path.toLowerCase();
	if (lower.endsWith(".cbh") || lower.endsWith(".2cbh")) return "chessbase";
	if (lower.endsWith(".cbdb")) return "database";
	return "pgn_file";
}

/** FNV-1a hash used for window labels (non-crypto). */
export function hashString(s: string): string {
	let h = 0x811c9dc5;
	for (let i = 0; i < s.length; i++) {
		h ^= s.charCodeAt(i);
		h = Math.imul(h, 0x01000193);
	}
	return (h >>> 0).toString(36);
}

export function clampPercent(value: number, min: number, max: number): number {
	return Math.max(min, Math.min(max, value));
}
