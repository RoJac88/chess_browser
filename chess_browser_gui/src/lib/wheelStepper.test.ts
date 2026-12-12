import { describe, expect, it } from "vitest";
import { createWheelStepper, type WheelSample } from "./wheelStepper";

const px = (deltaY: number, timeStamp: number): WheelSample => ({
	deltaY,
	deltaMode: 0,
	timeStamp,
});

function run(samples: WheelSample[], threshold = 40) {
	const step = createWheelStepper({ threshold, gestureGapMs: 200 });
	return samples.map(step);
}

describe("createWheelStepper", () => {
	it("steps once per mouse-wheel notch", () => {
		expect(run([px(100, 0), px(100, 300), px(-53, 600)])).toEqual([1, 1, -1]);
	});

	it("normalizes line-mode deltas (3 lines = one notch)", () => {
		expect(run([{ deltaY: 3, deltaMode: 1, timeStamp: 0 }])).toEqual([1]);
	});

	it("accumulates small trackpad deltas into one step per threshold", () => {
		// 20 events × 5px = 100px of travel → 2 steps, not 20.
		const samples = Array.from({ length: 20 }, (_, i) => px(5, i * 16));
		const steps = run(samples);
		expect(steps.filter((s) => s === 1)).toHaveLength(2);
		expect(steps.filter((s) => s !== 0 && s !== 1)).toHaveLength(0);
	});

	it("emits at most one step per event and drops the excess", () => {
		expect(run([px(500, 0), px(1, 10), px(1, 20)])).toEqual([1, 0, 0]);
	});

	it("restarts accumulation when the direction reverses", () => {
		expect(run([px(30, 0), px(-30, 16), px(-15, 32)])).toEqual([0, 0, -1]);
	});

	it("forgets leftover travel after an idle gap", () => {
		expect(run([px(30, 0), px(30, 1000)])).toEqual([0, 0]);
		expect(run([px(30, 0), px(30, 100)])).toEqual([0, 1]);
	});

	it("ignores zero-delta (horizontal-only) events", () => {
		expect(run([px(0, 0), px(0, 10)])).toEqual([0, 0]);
	});
});
