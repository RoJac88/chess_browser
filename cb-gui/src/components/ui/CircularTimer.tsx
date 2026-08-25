import { createSignal, onCleanup, onMount } from "solid-js";
import "./CircularTimer.css";

interface CircularTimerProps {
	durationMs: number;
	onComplete: () => void;
}

const RADIUS = 20;
const STROKE = 3;
const VIEWBOX = 48;
const CIRCUMFERENCE = 2 * Math.PI * RADIUS;

export function CircularTimer(props: CircularTimerProps) {
	const [remaining, setRemaining] = createSignal(props.durationMs);
	const [progress, setProgress] = createSignal(0);

	let startTime = Date.now();
	let rafId: number | null = null;
	let dialogEl: HTMLElement | null = null;

	const tick = () => {
		const elapsed = Date.now() - startTime;
		const clamped = Math.min(elapsed, props.durationMs);
		setRemaining(props.durationMs - clamped);
		setProgress(clamped / props.durationMs);
		if (clamped >= props.durationMs) {
			props.onComplete();
			return;
		}
		rafId = requestAnimationFrame(tick);
	};

	const resetTimer = () => {
		startTime = Date.now();
		setRemaining(props.durationMs);
		setProgress(0);
	};

	const handleMouseMove = () => {
		resetTimer();
	};

	const handleKeyDown = () => {
		resetTimer();
	};

	onMount(() => {
		dialogEl = document.querySelector(".dialog");
		if (dialogEl) {
			dialogEl.addEventListener("mousemove", handleMouseMove);
			dialogEl.addEventListener("keydown", handleKeyDown);
		}
		rafId = requestAnimationFrame(tick);
	});

	onCleanup(() => {
		if (rafId !== null) cancelAnimationFrame(rafId);
		if (dialogEl) {
			dialogEl.removeEventListener("mousemove", handleMouseMove);
			dialogEl.removeEventListener("keydown", handleKeyDown);
		}
	});

	const seconds = () => Math.ceil(remaining() / 1000);
	const dashOffset = () => CIRCUMFERENCE * (1 - progress());

	return (
		<div class="circular-timer">
			<svg
				class="circular-timer__svg"
				aria-hidden="true"
				viewBox={`0 0 ${VIEWBOX} ${VIEWBOX}`}
				width={VIEWBOX}
				height={VIEWBOX}
			>
				<circle
					class="circular-timer__track"
					cx={VIEWBOX / 2}
					cy={VIEWBOX / 2}
					r={RADIUS}
					fill="none"
					stroke-width={STROKE}
				/>
				<circle
					class="circular-timer__fill"
					cx={VIEWBOX / 2}
					cy={VIEWBOX / 2}
					r={RADIUS}
					fill="none"
					stroke-width={STROKE}
					stroke-dasharray={String(CIRCUMFERENCE)}
					stroke-dashoffset={String(dashOffset())}
					transform={`rotate(-90 ${VIEWBOX / 2} ${VIEWBOX / 2})`}
				/>
			</svg>
			<span class="circular-timer__text">{seconds()}s</span>
		</div>
	);
}
