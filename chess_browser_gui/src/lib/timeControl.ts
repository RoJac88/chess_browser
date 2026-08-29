import { clockParts } from "./commentTags";

export function parseTimeControl(
	value: string | undefined | null,
): number | null {
	const text = (value ?? "").trim();
	if (text === "" || text === "-" || text === "?") return null;

	const firstPeriod = text.split(":")[0];
	const withoutIncrement = firstPeriod.split("+")[0];
	const secondsPart = withoutIncrement.includes("/")
		? withoutIncrement.split("/")[1]
		: withoutIncrement;

	const seconds = Number.parseFloat(secondsPart);
	if (!Number.isFinite(seconds) || seconds < 0) return null;
	return seconds;
}

export function parseTimeControlIncrement(
	value: string | undefined | null,
): number {
	const text = (value ?? "").trim();
	if (text === "" || text === "-" || text === "?") return 0;

	const firstPeriod = text.split(":")[0];
	const plusIndex = firstPeriod.lastIndexOf("+");
	if (plusIndex === -1) return 0;

	const increment = Number.parseFloat(firstPeriod.slice(plusIndex + 1));
	return Number.isFinite(increment) && increment > 0 ? increment : 0;
}

export function parseClockValueToSeconds(value: string): number | null {
	const [hours, minutes, seconds] = clockParts(value);
	const h = hours === "" ? 0 : Number.parseFloat(hours);
	const m = minutes === "" ? 0 : Number.parseFloat(minutes);
	const s = seconds === "" ? 0 : Number.parseFloat(seconds);
	if (!Number.isFinite(h) || !Number.isFinite(m) || !Number.isFinite(s)) {
		return null;
	}
	return Math.floor(h * 3600 + m * 60 + s);
}

export function resolveTimeControlStart(
	customTags: [string, string][] | undefined,
	observedMove1MaxSeconds: number | null,
): string | null {
	if (!customTags) return null;
	const entry = customTags.find(([name]) => name === "TimeControl");
	if (!entry) return null;

	let base = parseTimeControl(entry[1]);
	if (base === null) return null;

	const increment = parseTimeControlIncrement(entry[1]);
	if (
		observedMove1MaxSeconds !== null &&
		observedMove1MaxSeconds > base + increment
	) {
		base *= 60;
	}

	return formatSeconds(base);
}

export function timeControlFromTags(
	customTags: [string, string][] | undefined,
): string | null {
	if (!customTags) return null;
	const entry = customTags.find(([name]) => name === "TimeControl");
	if (!entry) return null;
	const seconds = parseTimeControl(entry[1]);
	if (seconds === null) return null;
	return formatSeconds(seconds);
}

function formatSeconds(total: number): string {
	const t = Math.floor(total);
	const hours = Math.floor(t / 3600);
	const minutes = Math.floor((t % 3600) / 60);
	const seconds = t % 60;
	const mm = String(minutes).padStart(2, "0");
	const ss = String(seconds).padStart(2, "0");
	return `${hours}:${mm}:${ss}`;
}
