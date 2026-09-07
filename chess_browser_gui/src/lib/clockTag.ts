import type { CommentTag, GameTreeNode } from "../commands";

export function clockValue(node: GameTreeNode): string | null {
	return (
		node.tags.find((tag) => tag.key === "%clkc")?.value ??
		node.tags.find((tag) => tag.key === "%clk")?.value ??
		null
	);
}

export function initialClockValue(tags: CommentTag[]): string | null {
	return (
		tags.find((tag) => tag.key === "%clkc")?.value ??
		tags.find((tag) => tag.key === "%clk")?.value ??
		null
	);
}

export function formatClock(
	value: string | null,
	showSeconds: boolean,
	showFractional: boolean,
): string {
	if (value === null) return showSeconds ? "0:00:00" : "0:00";
	const match = /^(\d+):(\d{1,2})(?::(\d{1,2})(?:\.(\d+))?)?$/.exec(
		value.trim(),
	);
	if (!match) return value;
	const [, hours, minutes, seconds, fraction] = match;
	const minuteText = minutes.padStart(2, "0");
	if (!seconds || !showSeconds) return `${hours}:${minuteText}`;
	const secondText = seconds.padStart(2, "0");
	if (!fraction || !showFractional)
		return `${hours}:${minuteText}:${secondText}`;
	return `${hours}:${minuteText}:${secondText}.${fraction}`;
}
