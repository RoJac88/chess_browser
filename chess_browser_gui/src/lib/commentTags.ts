import type { CommentTag } from "../commands";

export const CLOCK_RE = /^(\d+):(\d{1,2}):(\d{1,2}(?:\.\d+)?)$/;
export const READONLY_TAGS = new Set(["%eval", "%csl", "%cal"]);
export const CLOCK_COMPONENTS = [0, 1, 2];

export function isClockTag(key: string): boolean {
	return key === "%clk" || key === "%clkc" || key === "%ct" || key === "%emt";
}

export function hasClockTag(tags: CommentTag[]): boolean {
	return tags.some((tag) => isClockTag(tag.key));
}

export function rawComment(comment: string, tags: CommentTag[]): string {
	const ordered = [...tags].sort((a, b) => a.key.localeCompare(b.key));
	const prefix = ordered.map((tag) => `[${tag.key} ${tag.value}]`).join(" ");
	return [prefix, comment.trim()].filter(Boolean).join(" ");
}

export function clockParts(value: string): [string, string, string] {
	const match = CLOCK_RE.exec(value.trim());
	if (match) return [match[1], match[2], match[3]];

	const parts = value.trim().split(":");
	return [parts[0] ?? "", parts[1] ?? "", parts[2] ?? ""];
}

export function formatClockParts(parts: string[]): string {
	const hours = parts[0] || "0";
	const minutes = (parts[1] || "0").padStart(2, "0");
	const seconds = (parts[2] || "0").padStart(2, "0");
	return `${hours}:${minutes}:${seconds}`;
}

export function clockPartDraft(
	parts: string[],
	index: number,
	currentValue: string,
): string {
	return parts[index] ?? clockParts(currentValue)[index];
}
