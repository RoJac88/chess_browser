import { fileOf, rankOf, squareTransform } from "./squares";
import type { Color, Square } from "./types";

/** Chessground disables animation below 70ms. */
const MIN_DURATION_MS = 70;

const MOVE_EASING = "cubic-bezier(0.2, 0.6, 0.35, 1)";

/** Effective animation duration in ms; 0 means animations are off. */
export function effectiveAnimDuration(animation: {
	enabled: boolean;
	duration: number;
}): number {
	return animation.enabled && animation.duration >= MIN_DURATION_MS
		? animation.duration
		: 0;
}

function cancelRunning(el: HTMLElement): void {
	for (const animation of el.getAnimations?.() ?? []) animation.cancel();
}

/** Animates a piece element from one square to another (FLIP-style, WAAPI). */
export function animateMove(
	el: HTMLElement,
	from: Square,
	to: Square,
	orientation: Color,
	duration: number,
): void {
	if (duration <= 0 || typeof el.animate !== "function") return;
	cancelRunning(el);
	el.animate(
		[
			{ transform: squareTransform(orientation, fileOf(from), rankOf(from)) },
			{ transform: squareTransform(orientation, fileOf(to), rankOf(to)) },
		],
		{ duration, easing: MOVE_EASING, fill: "none" },
	);
}

/** Cancels any running animations on the given elements. */
export function cancelAnimations(els: Iterable<HTMLElement>): void {
	for (const el of els) cancelRunning(el);
}
