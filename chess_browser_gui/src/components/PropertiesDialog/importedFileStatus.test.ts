import { describe, expect, it } from "vitest";
import type { SourcePresence } from "../../commands";
import { presenceVerdict } from "./importedFileStatus";

const presence = (overrides: Partial<SourcePresence>): SourcePresence => ({
	expected: 10,
	live: 10,
	restorable: 0,
	missing: 0,
	partial: false,
	...overrides,
});

describe("presenceVerdict", () => {
	it("untracked when presence is absent or expected unknown", () => {
		expect(presenceVerdict(null)).toEqual({
			kind: "neutral",
			label: "not tracked",
			tooltip: expect.stringContaining("Presence not tracked"),
		});
		expect(presenceVerdict(presence({ expected: null })).label).toBe(
			"not tracked",
		);
	});

	it("complete when every expected game is live", () => {
		expect(presenceVerdict(presence({ expected: 1, live: 1 }))).toEqual({
			kind: "success",
			label: "Complete",
			tooltip: "All 1 game present",
		});
		expect(presenceVerdict(presence({ expected: 0, live: 0 })).kind).toBe(
			"success",
		);
	});

	it("missing when nothing is live", () => {
		expect(
			presenceVerdict(
				presence({ expected: 7, live: 0, restorable: 2, missing: 5 }),
			),
		).toEqual({
			kind: "danger",
			label: "Missing",
			tooltip: "All 7 games missing",
		});
	});

	it("incomplete with rich tooltip when partially live", () => {
		expect(
			presenceVerdict(
				presence({ expected: 10, live: 6, restorable: 3, missing: 1 }),
			),
		).toEqual({
			kind: "warning",
			label: "Incomplete",
			tooltip: "6/10 present · 3 deleted, 1 missing — reimport to restore",
		});
		expect(
			presenceVerdict(presence({ expected: 10, live: 9, missing: 1 })).label,
		).toBe("Incomplete");
	});

	it("partial when the last import was cancelled, overriding the counts", () => {
		// An aborted import commits `expected == live` with nothing missing —
		// the counts alone would read as Complete.
		const partial = { partial: true };
		expect(presenceVerdict(presence(partial))).toEqual({
			kind: "warning",
			label: "Partial",
			tooltip: expect.stringContaining("cancelled before completion"),
		});
		expect(presenceVerdict(presence({ ...partial, live: 0 })).label).toBe(
			"Partial",
		);
		expect(
			presenceVerdict(
				presence({ ...partial, live: 6, restorable: 3, missing: 1 }),
			).label,
		).toBe("Partial");
	});
});
