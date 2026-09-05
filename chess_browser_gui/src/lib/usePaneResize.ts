import { createSignal, onCleanup } from "solid-js";
import { clampPercent } from "./path";

/**
 * Shared pane-resize handling for the app sidebar (left-anchored) and the
 * GameViewer moves pane (right-anchored). Persists the percent under
 * `storageKey`; `legacyLoadPx` optionally migrates an old pixel-based key.
 *
 * Call `startResize(e, container)` from the divider's `onMouseDown` and
 * register `onMouseMove`/`endResize` on `window` while resizing (or let the
 * returned `installWindowHandlers` do it inside `onMount`).
 */
export function createPaneResize(options: {
	storageKey: string;
	min: number;
	max: number;
	defaultPercent: number;
	anchor: "left" | "right";
	legacyLoadPx?: () => number | null;
}) {
	const loadPercent = (): number | null => {
		try {
			const raw = localStorage.getItem(options.storageKey);
			if (raw == null) return null;
			const n = Number(raw);
			return Number.isFinite(n) ? n : null;
		} catch {
			return null;
		}
	};
	const save = (v: number): void => {
		try {
			localStorage.setItem(options.storageKey, String(v));
		} catch {
			// ignore
		}
	};

	const initial = (): number => {
		const saved = loadPercent();
		if (saved != null) return saved;
		if (options.legacyLoadPx) {
			const px = options.legacyLoadPx();
			if (px != null) return (px / window.innerWidth) * 100;
		}
		return options.defaultPercent;
	};

	const [percent, setPercent] = createSignal<number>(
		clampPercent(initial(), options.min, options.max),
	);
	const [resizing, setResizing] = createSignal(false);

	function computePercent(e: MouseEvent, container: HTMLElement): number {
		const bounds = container.getBoundingClientRect();
		const raw =
			options.anchor === "left"
				? ((e.clientX - bounds.left) / bounds.width) * 100
				: ((bounds.right - e.clientX) / bounds.width) * 100;
		return clampPercent(raw, options.min, options.max);
	}

	function startResize(
		e: MouseEvent,
		container: HTMLElement | null | undefined,
	): void {
		if (!container) return;
		e.preventDefault();
		setPercent(computePercent(e, container));
		setResizing(true);
	}

	function handleMouseMove(
		e: MouseEvent,
		container: HTMLElement | null | undefined,
	): void {
		if (!resizing() || !container) return;
		setPercent(computePercent(e, container));
	}

	function endResize(): void {
		if (!resizing()) return;
		setResizing(false);
		save(percent());
	}

	/** Registers window-level drag listeners; call inside `onMount`. */
	function installWindowHandlers(
		getContainer: () => HTMLElement | null | undefined,
	): void {
		const onMove = (e: MouseEvent) => handleMouseMove(e, getContainer());
		const onUp = () => endResize();
		window.addEventListener("mousemove", onMove);
		window.addEventListener("mouseup", onUp);
		onCleanup(() => {
			window.removeEventListener("mousemove", onMove);
			window.removeEventListener("mouseup", onUp);
		});
	}

	return {
		percent,
		setPercent: (v: number) =>
			setPercent(clampPercent(v, options.min, options.max)),
		resizing,
		startResize,
		handleMouseMove,
		endResize,
		installWindowHandlers,
		save,
	};
}
