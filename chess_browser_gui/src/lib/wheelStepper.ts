/**
 * Turns a stream of wheel events into discrete move-navigation steps.
 *
 * A mouse wheel notch is one large event, but trackpads (and smooth-scrolling
 * mice) emit dozens of small events per gesture, often followed by kinetic
 * momentum. Stepping once per event makes a light swipe skip through half a
 * game, so deltas are accumulated and a step is emitted per `threshold`
 * pixels travelled, at most one per event.
 */

/** Minimal slice of `WheelEvent` the stepper reads (testable without DOM). */
export interface WheelSample {
	deltaY: number;
	/** 0 = pixels, 1 = lines, 2 = pages (`WheelEvent.DOM_DELTA_*`). */
	deltaMode: number;
	timeStamp: number;
}

export interface WheelStepperOptions {
	/** Pixels of travel per step. Must not exceed one mouse-wheel notch
	 * (browsers report a notch as roughly 40–120px) so a notch still moves
	 * exactly one ply. */
	threshold?: number;
	/** Idle gap after which a new gesture starts with an empty accumulator,
	 * so leftover travel from a previous swipe never adds a stray step. */
	gestureGapMs?: number;
}

export const DEFAULT_WHEEL_THRESHOLD_PX = 40;
export const DEFAULT_GESTURE_GAP_MS = 200;

const LINE_HEIGHT_PX = 16;
const PAGE_HEIGHT_PX = 800;

export function normalizeWheelDelta(sample: WheelSample): number {
	switch (sample.deltaMode) {
		case 1:
			return sample.deltaY * LINE_HEIGHT_PX;
		case 2:
			return sample.deltaY * PAGE_HEIGHT_PX;
		default:
			return sample.deltaY;
	}
}

/** Returns a function mapping each wheel sample to a step: 1 (forward),
 * -1 (back) or 0 (keep accumulating). */
export function createWheelStepper(
	options: WheelStepperOptions = {},
): (sample: WheelSample) => -1 | 0 | 1 {
	const threshold = options.threshold ?? DEFAULT_WHEEL_THRESHOLD_PX;
	const gestureGapMs = options.gestureGapMs ?? DEFAULT_GESTURE_GAP_MS;
	let accumulated = 0;
	let lastTime = Number.NEGATIVE_INFINITY;

	return (sample) => {
		const delta = normalizeWheelDelta(sample);
		if (sample.timeStamp - lastTime > gestureGapMs) accumulated = 0;
		lastTime = sample.timeStamp;
		if (delta === 0) return 0;
		// Reversing direction starts over instead of first paying back the
		// travel accumulated the other way.
		if (Math.sign(delta) !== Math.sign(accumulated)) accumulated = 0;
		accumulated += delta;
		if (Math.abs(accumulated) < threshold) return 0;
		const step = accumulated > 0 ? 1 : -1;
		// One step per event, and the excess is dropped: a single large event
		// (fast flick) must not queue a burst of steps for the next events.
		accumulated = 0;
		return step;
	};
}
