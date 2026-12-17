/**
 * Display text for trackers: source names, filter summaries and run times.
 * Shared by the tracker dialog, the Settings list and a database's Trackers
 * dialog so every surface words a tracker the same way.
 */
import type {
	TrackerFilters,
	TrackerProvider,
	TrackerResourceType,
	TrackerTimeControl,
	TrackerVariant,
} from "../commands";

export const PROVIDER_LABEL: Record<TrackerProvider, string> = {
	lichess: "Lichess",
	chess_com: "Chess.com",
};

export const TIME_CONTROL_LABELS: Record<TrackerTimeControl, string> = {
	ultra_bullet: "UltraBullet",
	bullet: "Bullet",
	blitz: "Blitz",
	rapid: "Rapid",
	classical: "Classical",
	correspondence: "Correspondence",
};

export const VARIANT_LABELS: Record<TrackerVariant, string> = {
	standard: "Standard",
	chess960: "Chess960",
	crazyhouse: "Crazyhouse",
	antichess: "Antichess",
	atomic: "Atomic",
	horde: "Horde",
	king_of_the_hill: "King of the Hill",
	racing_kings: "Racing Kings",
	three_check: "Three-check",
};

/** "Lichess player", "Lichess broadcast", "Chess.com player". */
export function sourceLabel(
	provider: TrackerProvider,
	resource: TrackerResourceType,
): string {
	const kind = resource === "broadcast_games" ? "broadcast" : "player";
	return `${PROVIDER_LABEL[provider]} ${kind}`;
}

/** What the tracker follows: "@DrNykterstein" or the broadcast id. */
export function targetText(
	resource: TrackerResourceType,
	target: string | null | undefined,
): string {
	if (!target) return "";
	return resource === "broadcast_games" ? target : `@${target}`;
}

function formatDay(ms: number): string {
	return new Date(ms).toLocaleDateString(undefined, {
		year: "numeric",
		month: "short",
		day: "numeric",
		timeZone: "UTC",
	});
}

/**
 * One-line summary of the active filters, e.g.
 * "UltraBullet, Blitz · King of the Hill · Rated · since Jan 1, 2025".
 * Empty when nothing is filtered.
 */
export function filterSummary(filters: TrackerFilters): string {
	const parts: string[] = [];
	if (filters.timeControls.length > 0)
		parts.push(
			filters.timeControls.map((tc) => TIME_CONTROL_LABELS[tc]).join(", "),
		);
	if (filters.variants.length > 0)
		parts.push(filters.variants.map((v) => VARIANT_LABELS[v]).join(", "));
	if (filters.rated === true) parts.push("Rated");
	if (filters.rated === false) parts.push("Casual");
	if (filters.color === "white") parts.push("As White");
	if (filters.color === "black") parts.push("As Black");
	if (filters.opponent) parts.push(`vs ${filters.opponent}`);
	if (filters.since != null) parts.push(`since ${formatDay(filters.since)}`);
	if (filters.until != null) parts.push(`until ${formatDay(filters.until)}`);
	if (filters.max != null)
		parts.push(`max ${filters.max.toLocaleString()} per run`);
	return parts.join(" · ");
}

/**
 * Coarse relative time for a Unix timestamp in seconds: "just now",
 * "5 min ago", "3 hours ago", "yesterday", "4 days ago", then the date.
 * Future times read "in 20 min" / "in 2 hours" (retry schedules).
 */
export function relativeTime(
	seconds: number | null,
	nowMs: number = Date.now(),
): string {
	if (seconds == null) return "never";
	const diff = Math.round(nowMs / 1000 - seconds);
	const future = diff < 0;
	const abs = Math.abs(diff);
	const phrase = (n: number, unit: string) => {
		const text = `${n} ${unit}${n === 1 || unit === "min" ? "" : "s"}`;
		return future ? `in ${text}` : `${text} ago`;
	};
	if (abs < 60) return future ? "in a moment" : "just now";
	if (abs < 3600) return phrase(Math.floor(abs / 60), "min");
	if (abs < 86_400) return phrase(Math.floor(abs / 3600), "hour");
	if (!future && abs < 2 * 86_400) return "yesterday";
	if (abs < 7 * 86_400) return phrase(Math.floor(abs / 86_400), "day");
	return new Date(seconds * 1000).toLocaleDateString(undefined, {
		year: "numeric",
		month: "short",
		day: "numeric",
	});
}

/** Full local timestamp for tooltips next to a relative time. */
export function absoluteTime(seconds: number | null): string | undefined {
	if (seconds == null) return undefined;
	return new Date(seconds * 1000).toLocaleString();
}

/** How often a tracker refreshes: "every hour", "every 6 hours", "daily". */
export function refreshLabel(staleAfterSecs: number): string {
	const hours = Math.max(1, Math.round(staleAfterSecs / 3600));
	if (hours === 1) return "every hour";
	if (hours === 24) return "daily";
	if (hours === 168) return "weekly";
	if (hours % 24 === 0) return `every ${hours / 24} days`;
	return `every ${hours} hours`;
}

/** "last run 2 hours ago", or "never run". */
export function lastRunText(seconds: number | null): string {
	return seconds == null ? "never run" : `last run ${relativeTime(seconds)}`;
}
