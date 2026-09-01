import {
	type Accessor,
	createEffect,
	createSignal,
	onCleanup,
	untrack,
} from "solid-js";
import type { ConfigStore } from "./configStore";
import type { Color, DrawShape, Square } from "./types";

export interface DrawBrush {
	color: string;
	opacity: number;
	lineWidth: number;
}

/** chessground's default brush table (subset used by the GUI's %csl/%cal palette). */
export const DRAW_BRUSHES: Record<string, DrawBrush> = {
	green: { color: "#15781B", opacity: 1, lineWidth: 10 },
	red: { color: "#882020", opacity: 1, lineWidth: 10 },
	blue: { color: "#003088", opacity: 1, lineWidth: 10 },
	yellow: { color: "#e68f00", opacity: 1, lineWidth: 10 },
};

const BRUSH_ORDER = ["green", "red", "blue", "yellow"];
const FALLBACK_BRUSH: DrawBrush = DRAW_BRUSHES.green;

export interface DrawCurrent {
	orig: Square;
	/** Square under the pointer; `undefined` while off-board. */
	mouseSq?: Square;
	/** Arrow destination (`undefined` for a circle or while off-board). */
	dest?: Square;
	brush: string;
}

/** Gesture-enabled: cg mode, not viewOnly, `drawable.enabled`. */
export type DrawableEnabled = () => boolean;

export interface Drawable {
	/** Render list: host-configured shapes, locally overridden between gesture and host echo. */
	shapes: Accessor<DrawShape[]>;
	/** In-progress gesture, rendered as a live preview. */
	current: Accessor<DrawCurrent | undefined>;
	/** Right-button press starts a drawing gesture. */
	onPointerDown: (e: PointerEvent) => void;
	/** Prevents the native menu while drawing gestures are enabled. */
	onContextMenu: (e: MouseEvent) => void;
	/** Discards the in-progress gesture (mode switches, cancelMove). */
	reset: () => void;
}

export interface DrawableDeps {
	enabled: DrawableEnabled;
	squareFromEvent: (e: PointerEvent) => Square | undefined;
	squareAtPoint: (x: number, y: number) => Square | undefined;
}

const sameEndpoints = (
	a: DrawShape,
	b: { orig: Square; dest?: Square },
): boolean => a.orig === b.orig && a.dest === b.dest;

/** chessground's brush modifier mapping: shift/ctrl+right → red, alt/meta → blue, both → yellow. */
const eventBrush = (e: PointerEvent): string => {
	const modA = (e.shiftKey || e.ctrlKey) && e.button === 2;
	const modB = e.altKey || e.metaKey || e.getModifierState?.("AltGraph");
	return BRUSH_ORDER[(modA ? 1 : 0) + (modB ? 2 : 0)];
};

/**
 * Clean-room subset of chessground's drawable layer: right-click drag draws an
 * arrow, right-click click draws a circle, re-drawing the same endpoints erases
 * (re-coloring when the brush differs). Shapes are host-owned via
 * `config.drawable.shapes`; completed gestures emit the merged list through
 * `onChange` and take visual precedence until the host echoes them.
 */
export function createDrawable(
	config: ConfigStore,
	deps: DrawableDeps,
): Drawable {
	const [current, setCurrent] = createSignal<DrawCurrent | undefined>(
		undefined,
	);
	const [override, setOverride] = createSignal<DrawShape[] | null>(null);

	// A config.shapes change (host echo) makes the config authoritative again.
	// Track the shapes' content, not just the reference: configStore's
	// reconcile patches arrays in place, so the property reference may never
	// change even when the host swaps in a different move's shapes.
	createEffect(() => {
		const shapes = config.drawable?.shapes;
		if (shapes) {
			for (const s of shapes) {
				void s.orig;
				void s.dest;
				void s.brush;
			}
		}
		untrack(() => setOverride(null));
	});

	const shapes = (): DrawShape[] => override() ?? config.drawable?.shapes ?? [];

	const removeWindowListeners = (): void => {
		window.removeEventListener("pointermove", onPointerMove);
		window.removeEventListener("pointerup", onPointerUp);
		window.removeEventListener("pointercancel", onPointerCancel);
	};

	const onPointerMove = (e: PointerEvent): void => {
		const cur = current();
		if (!cur) return;
		const mouseSq = deps.squareAtPoint(e.clientX, e.clientY);
		setCurrent({
			...cur,
			mouseSq: mouseSq ?? undefined,
			dest: mouseSq !== undefined && mouseSq !== cur.orig ? mouseSq : undefined,
		});
	};

	const onPointerUp = (): void => {
		const cur = current();
		removeWindowListeners();
		setCurrent(undefined);
		if (!cur || cur.mouseSq === undefined) return;
		const merged = shapes();
		const similar = merged.find((s) => sameEndpoints(s, cur));
		const next = merged.filter((s) => !sameEndpoints(s, cur));
		if (!similar || similar.brush !== cur.brush) {
			next.push({ orig: cur.orig, dest: cur.dest, brush: cur.brush });
		}
		setOverride(next);
		config.drawable?.onChange?.(next);
	};

	const onPointerCancel = (): void => {
		removeWindowListeners();
		setCurrent(undefined);
	};

	const onPointerDown = (e: PointerEvent): void => {
		if (!deps.enabled() || e.button !== 2) return;
		const orig = deps.squareFromEvent(e);
		if (orig === undefined) return;
		e.preventDefault();
		// mouseSq starts on the pressed square: a click without drag is a
		// circle (chessground parity).
		setCurrent({ orig, mouseSq: orig, brush: eventBrush(e) });
		window.addEventListener("pointermove", onPointerMove);
		window.addEventListener("pointerup", onPointerUp);
		window.addEventListener("pointercancel", onPointerCancel);
	};

	const onContextMenu = (e: MouseEvent): void => {
		if (deps.enabled()) e.preventDefault();
	};

	onCleanup(removeWindowListeners);

	return {
		shapes,
		current,
		onPointerDown,
		onContextMenu,
		reset: (): void => {
			removeWindowListeners();
			setCurrent(undefined);
		},
	};
}

/** SVG user-unit center of a square in an 8×8 viewBox centered on the board. */
export function squareCenter(sq: Square, orientation: Color): [number, number] {
	const file = sq.charCodeAt(0) - 97;
	const rank = Number.parseInt(sq[1] ?? "1", 10) - 1;
	return orientation === "white"
		? [file - 3.5, 3.5 - rank]
		: [3.5 - file, rank - 3.5];
}

/** Resolves a shape's effective brush (brush table + per-shape overrides). */
export function brushOf(shape: DrawShape): DrawBrush {
	const base =
		(shape.brush !== undefined ? DRAW_BRUSHES[shape.brush] : undefined) ??
		FALLBACK_BRUSH;
	return {
		color: shape.color ?? base.color,
		opacity: shape.opacity ?? base.opacity,
		lineWidth: shape.lineWidth ?? base.lineWidth,
	};
}

const CIRCLE_WIDTHS = [3 / 64, 4 / 64]; // [current, settled]
const ARROW_MARGIN = 10 / 64;

export interface CircleAttrs {
	cx: number;
	cy: number;
	r: number;
	stroke: string;
	"stroke-width": number;
	opacity: number;
	fill: "none";
}

export function circleAttrs(
	shape: DrawShape,
	orientation: Color,
	current: boolean,
): CircleAttrs {
	const b = brushOf(shape);
	const [cx, cy] = squareCenter(shape.orig, orientation);
	const width = current ? CIRCLE_WIDTHS[0] : CIRCLE_WIDTHS[1];
	return {
		cx,
		cy,
		r: 0.5 - width / 2,
		stroke: b.color,
		"stroke-width": width,
		opacity: b.opacity * (current ? 0.9 : 1),
		fill: "none",
	};
}

export interface ArrowAttrs {
	x1: number;
	y1: number;
	x2: number;
	y2: number;
	stroke: string;
	"stroke-width": number;
	opacity: number;
	"marker-end": string | undefined;
}

export function arrowAttrs(
	shape: DrawShape,
	orientation: Color,
	current: boolean,
): ArrowAttrs {
	const b = brushOf(shape);
	const from = squareCenter(shape.orig, orientation);
	const to = squareCenter(shape.dest ?? shape.orig, orientation);
	const angle = Math.atan2(to[1] - from[1], to[0] - from[0]);
	const margin = ARROW_MARGIN;
	return {
		x1: from[0],
		y1: from[1],
		x2: to[0] - Math.cos(angle) * margin,
		y2: to[1] - Math.sin(angle) * margin,
		stroke: b.color,
		"stroke-width": ((b.lineWidth || 10) * (current ? 0.85 : 1)) / 64,
		opacity: b.opacity * (current ? 0.9 : 1),
		"marker-end":
			shape.brush !== undefined
				? `url(#scg-arrowhead-${shape.brush})`
				: undefined,
	};
}
