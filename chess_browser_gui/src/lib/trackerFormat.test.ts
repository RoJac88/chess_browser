import { describe, expect, it } from "vitest";
import type { TrackerFilters } from "../commands";
import {
	filterSummary,
	refreshLabel,
	relativeTime,
	sourceLabel,
	targetText,
} from "./trackerFormat";

const NONE: TrackerFilters = {
	since: null,
	until: null,
	max: null,
	timeControls: [],
	variants: [],
	rated: null,
	color: null,
	opponent: null,
	extra: {},
};

describe("sourceLabel / targetText", () => {
	it("names each provider and resource pair", () => {
		expect(sourceLabel("lichess", "player_games")).toBe("Lichess player");
		expect(sourceLabel("lichess", "broadcast_games")).toBe("Lichess broadcast");
		expect(sourceLabel("chess_com", "player_games")).toBe("Chess.com player");
	});

	it("prefixes players with @ but not broadcasts", () => {
		expect(targetText("player_games", "Hikaru")).toBe("@Hikaru");
		expect(targetText("broadcast_games", "x7Pq2Rk9")).toBe("x7Pq2Rk9");
		expect(targetText("player_games", null)).toBe("");
	});
});

describe("filterSummary", () => {
	it("is empty when nothing is filtered", () => {
		expect(filterSummary(NONE)).toBe("");
	});

	it("uses display names, not enum values", () => {
		expect(
			filterSummary({
				...NONE,
				timeControls: ["ultra_bullet", "blitz"],
				variants: ["king_of_the_hill"],
				rated: true,
				color: "black",
				opponent: "Hikaru",
			}),
		).toBe(
			"UltraBullet, Blitz · King of the Hill · Rated · As Black · vs Hikaru",
		);
	});

	it("formats dates as calendar days in UTC", () => {
		const summary = filterSummary({ ...NONE, since: Date.UTC(2025, 0, 1) });
		expect(summary.startsWith("since ")).toBe(true);
		expect(summary).toContain("2025");
		expect(summary).not.toContain("2025-01-01");
	});
});

describe("relativeTime", () => {
	const now = Date.UTC(2026, 11, 16, 12, 0, 0);
	const at = (secondsAgo: number) => now / 1000 - secondsAgo;

	it("handles missing and very recent times", () => {
		expect(relativeTime(null, now)).toBe("never");
		expect(relativeTime(at(20), now)).toBe("just now");
	});

	it("steps through minutes, hours, yesterday and days", () => {
		expect(relativeTime(at(5 * 60), now)).toBe("5 min ago");
		expect(relativeTime(at(3600), now)).toBe("1 hour ago");
		expect(relativeTime(at(3 * 3600), now)).toBe("3 hours ago");
		expect(relativeTime(at(30 * 3600), now)).toBe("yesterday");
		expect(relativeTime(at(4 * 86_400), now)).toBe("4 days ago");
	});

	it("reads future times as upcoming", () => {
		expect(relativeTime(at(-20 * 60), now)).toBe("in 20 min");
		expect(relativeTime(at(-2 * 3600), now)).toBe("in 2 hours");
	});

	it("falls back to a date after a week", () => {
		expect(relativeTime(at(30 * 86_400), now)).toMatch(/2026/);
	});
});

describe("refreshLabel", () => {
	it("names the common presets and falls back to hours or days", () => {
		expect(refreshLabel(3600)).toBe("every hour");
		expect(refreshLabel(6 * 3600)).toBe("every 6 hours");
		expect(refreshLabel(24 * 3600)).toBe("daily");
		expect(refreshLabel(168 * 3600)).toBe("weekly");
		expect(refreshLabel(48 * 3600)).toBe("every 2 days");
		expect(refreshLabel(60)).toBe("every hour");
	});
});
