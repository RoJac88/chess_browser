import {
	type Accessor,
	createEffect,
	createSignal,
	onCleanup,
	untrack,
} from "solid-js";
import type { ConfigStore } from "./configStore";
import type {
	BrushOverrides,
	Color,
	DrawBrush,
	DrawShape,
	Square,
} from "./types";

export type { BrushOverrides, DrawBrush } from "./types";

/**
 * Default brush table: chessground's annotation subset (green/red/blue/yellow,
 * the %csl/%cal palette and the modifier-mapping brushes) plus the host-driven
 * `lastMove` and `engine` brushes. Colors are CSS custom property references
 * (see `DrawBrush.color`).
 */
export const DRAW_BRUSHES: Record<string, DrawBrush> = {
	green: {
		color: "var(--scg-brush-green, #15781B)",
		opacity: 1,
		lineWidth: 10,
	},
	red: { color: "var(--scg-brush-red, #882020)", opacity: 1, lineWidth: 10 },
	blue: { color: "var(--scg-brush-blue, #003088)", opacity: 1, lineWidth: 10 },
	yellow: {
		color: "var(--scg-brush-yellow, #e68f00)",
		opacity: 1,
		lineWidth: 10,
	},
	// Previous-move arrow: purple to stand apart from every drawable color,
	// and slightly thinner than the annotation brushes.
	lastMove: {
		color: "var(--scg-brush-last-move, #8B5CF6)",
		opacity: 0.8,
		lineWidth: 6,
	},
	// Engine suggestion arrow: dashed and thinner to read as machine-drawn;
	// per-suggestion opacity is layered on by the host (rank ramp).
	engine: {
		color: "var(--scg-brush-engine, #0092CC)",
		opacity: 1,
		lineWidth: 6,
		dashArray: "0.18 0.14",
	},
};

const BRUSH_ORDER = ["green", "red", "blue", "yellow"];
const FALLBACK_BRUSH: DrawBrush = DRAW_BRUSHES.green;

/**
 * Merges host brush overrides over `DRAW_BRUSHES`. Unknown names become new
 * brushes (missing fields fall back to the fallback brush's values); known
 * names patch field-wise. Override colors are concrete and win over the
 * built-in `var()` references.
 */
export function resolveBrushes(
	overrides?: BrushOverrides,
): Record<string, DrawBrush> {
	if (!overrides) return DRAW_BRUSHES;
	const merged: Record<string, DrawBrush> = { ...DRAW_BRUSHES };
	for (const [name, patch] of Object.entries(overrides)) {
		if (!patch) continue;
		const base = merged[name] ?? FALLBACK_BRUSH;
		merged[name] = {
			color: patch.color ?? base.color,
			opacity: patch.opacity ?? base.opacity,
			lineWidth: patch.lineWidth ?? base.lineWidth,
			dashArray: patch.dashArray ?? base.dashArray,
		};
	}
	return merged;
}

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

/**
 * SVG transform anchoring a square's top-left corner, for `customSvg` shapes:
 * chessground's custom-svg convention (its custom layer's `-3.5` viewBox makes
 * `pos2user` centers land on corners) folded into this component's single
 * `-4 -4 8 8` space. The shape's `customSvg` fragment is authored in a 0–100
 * box and scaled to one square by the wrapping `<svg width="1" height="1">`.
 */
export function customSvgTransform(orig: Square, orientation: Color): string {
	const [cx, cy] = squareCenter(orig, orientation);
	return `translate(${cx - 0.5} ${cy - 0.5})`;
}

/**
 * A shape that renders as a positioned custom SVG box instead of an
 * arrow/circle. A `customSvg` set alongside a brush keeps brush rendering
 * (the fragment is ignored) so the two feature sets stay independent.
 */
export function isCustomSvgShape(shape: DrawShape): boolean {
	return shape.customSvg !== undefined && shape.brush === undefined;
}

/** Resolves a shape's effective brush (brush table + per-shape overrides). */
export function brushOf(
	shape: DrawShape,
	brushes: Record<string, DrawBrush> = DRAW_BRUSHES,
): DrawBrush {
	const base =
		(shape.brush !== undefined ? brushes[shape.brush] : undefined) ??
		FALLBACK_BRUSH;
	return {
		color: shape.color ?? base.color,
		opacity: shape.opacity ?? base.opacity,
		lineWidth: shape.lineWidth ?? base.lineWidth,
		dashArray: base.dashArray,
	};
}

const CIRCLE_WIDTHS = [3 / 64, 4 / 64]; // [current, settled]
const ARROW_MARGIN = 10 / 64;

export interface CircleAttrs {
	cx: number;
	cy: number;
	r: number;
	"stroke-width": number;
	opacity: number;
	fill: "none";
}

export function circleAttrs(
	shape: DrawShape,
	orientation: Color,
	current: boolean,
	brushes: Record<string, DrawBrush> = DRAW_BRUSHES,
): CircleAttrs {
	const b = brushOf(shape, brushes);
	const [cx, cy] = squareCenter(shape.orig, orientation);
	const width = current ? CIRCLE_WIDTHS[0] : CIRCLE_WIDTHS[1];
	return {
		cx,
		cy,
		r: 0.5 - width / 2,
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
	"stroke-width": number;
	opacity: number;
	"marker-end": string | undefined;
	/** SVG stroke-dasharray for dashed brushes (arrows only). */
	"stroke-dasharray": string | undefined;
}

export function arrowAttrs(
	shape: DrawShape,
	orientation: Color,
	current: boolean,
	brushes: Record<string, DrawBrush> = DRAW_BRUSHES,
): ArrowAttrs {
	const b = brushOf(shape, brushes);
	const from = squareCenter(shape.orig, orientation);
	const to = squareCenter(shape.dest ?? shape.orig, orientation);
	const angle = Math.atan2(to[1] - from[1], to[0] - from[0]);
	const margin = ARROW_MARGIN;
	return {
		x1: from[0],
		y1: from[1],
		x2: to[0] - Math.cos(angle) * margin,
		y2: to[1] - Math.sin(angle) * margin,
		"stroke-width": ((b.lineWidth || 10) * (current ? 0.85 : 1)) / 64,
		opacity: b.opacity * (current ? 0.9 : 1),
		"marker-end":
			shape.brush !== undefined
				? `url(#scg-arrowhead-${shape.brush})`
				: undefined,
		"stroke-dasharray": b.dashArray,
	};
}
