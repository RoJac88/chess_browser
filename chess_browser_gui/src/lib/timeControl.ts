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

export function formatTimeControlClock(
	value: string | undefined | null,
): string | null {
	const seconds = parseTimeControl(value);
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

export function timeControlFromTags(
	customTags: [string, string][] | undefined,
): string | null {
	if (!customTags) return null;
	const entry = customTags.find(([name]) => name === "TimeControl");
	if (!entry) return null;
	return formatTimeControlClock(entry[1]);
}
