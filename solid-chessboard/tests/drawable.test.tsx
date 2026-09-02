import { createStore, reconcile, type SetStoreFunction } from "solid-js/store";
import { render } from "solid-js/web";
import {
	afterEach,
	beforeEach,
	describe,
	expect,
	it,
	type Mock,
	vi,
} from "vitest";
import { Board } from "../src/Board";
import { createMockSuggester } from "../src/heumasMock";
import type { BoardConfig, Dests, DrawShape } from "../src/types";

const tick = () => new Promise<void>((resolve) => setTimeout(resolve, 0));

function pointer(
	type: string,
	target: Element,
	opts: MouseEventInit = {},
): void {
	target.dispatchEvent(
		new MouseEvent(type, {
			bubbles: true,
			cancelable: true,
			button: 2,
			...opts,
		}),
	);
}

describe("drawable", () => {
	let host: HTMLElement;
	let onChange: Mock<(shapes: DrawShape[]) => void>;
	let elementFromPoint: Mock<(x: number, y: number) => Element | null>;
	let originalElementFromPoint:
		| ((x: number, y: number) => Element | null)
		| undefined;

	beforeEach(() => {
		host = document.createElement("div");
		document.body.appendChild(host);
		onChange = vi.fn();
		originalElementFromPoint = document.elementFromPoint;
		elementFromPoint = vi.fn(() => squareEl("e6"));
		document.elementFromPoint = elementFromPoint;
	});

	afterEach(() => {
		host.remove();
		if (originalElementFromPoint) {
			document.elementFromPoint = originalElementFromPoint;
		}
	});

	function squareEl(sq: string): HTMLElement {
		const el = host.querySelector(`.scg-square[data-square="${sq}"]`);
		if (!el) throw new Error(`missing square ${sq}`);
		return el as HTMLElement;
	}

	function shapeEls(): Element[] {
		return [...host.querySelectorAll(".scg-shapes circle, .scg-shapes line")];
	}

	function setup(config: BoardConfig): SetStoreFunction<BoardConfig> {
		const [store, setStore] = createStore<BoardConfig>(config);
		render(() => <Board config={store} />, host);
		return setStore;
	}

	it("renders configured shapes: circle and arrow with brush colors", () => {
		setup({
			fen: "8/8/8/8/8/8/8/8",
			animation: { enabled: false },
			drawable: {
				enabled: true,
				shapes: [
					{ orig: "e4", brush: "green" },
					{ orig: "a1", dest: "h8", brush: "red" },
				],
			},
		});
		expect(shapeEls()).toHaveLength(2);
		const circle = host.querySelector(".scg-shapes circle");
		// Brush colors are var() references applied as inline styles (SVG
		// presentation attributes cannot hold var()).
		expect(circle?.getAttribute("style")).toContain("--scg-brush-green");
		const line = host.querySelector(".scg-shapes line");
		expect(line?.getAttribute("style")).toContain("--scg-brush-red");
		expect(line?.getAttribute("marker-end")).toBe("url(#scg-arrowhead-red)");
	});

	it("renders host autoShapes beneath user shapes, dashed, excluded from onChange", () => {
		setup({
			fen: "8/8/8/8/8/8/8/8",
			animation: { enabled: false },
			drawable: {
				enabled: true,
				onChange,
				shapes: [{ orig: "a1", dest: "h8", brush: "green" }],
				autoShapes: [{ orig: "e2", dest: "e4", brush: "engine" }],
			},
		});
		const els = shapeEls();
		expect(els).toHaveLength(2);
		// autoShapes paint first (beneath user drawings) with the engine
		// brush's dashed stroke.
		expect(els[0].getAttribute("marker-end")).toBe(
			"url(#scg-arrowhead-engine)",
		);
		expect(els[0].getAttribute("stroke-dasharray")).toBe("0.18 0.14");
		expect(els[1].getAttribute("marker-end")).toBe("url(#scg-arrowhead-green)");
		expect(els[1].getAttribute("stroke-dasharray")).toBeNull();
		// Drawing a fresh shape emits only user shapes — autoShapes never
		// round-trip through onChange.
		pointer("pointerdown", squareEl("d2"));
		elementFromPoint.mockReturnValue(squareEl("d4"));
		window.dispatchEvent(
			new MouseEvent("pointermove", {
				bubbles: true,
				clientX: 10,
				clientY: 10,
			}),
		);
		window.dispatchEvent(new MouseEvent("pointerup", { bubbles: true }));
		expect(onChange).toHaveBeenCalledWith([
			{ orig: "a1", dest: "h8", brush: "green" },
			{ orig: "d2", dest: "d4", brush: "green" },
		]);
	});

	it("renders autoShapes alone (previous-move brush is solid)", () => {
		setup({
			fen: "8/8/8/8/8/8/8/8",
			animation: { enabled: false },
			drawable: {
				enabled: true,
				autoShapes: [{ orig: "e2", dest: "e4", brush: "lastMove" }],
			},
		});
		const els = shapeEls();
		expect(els).toHaveLength(1);
		expect(els[0].getAttribute("marker-end")).toBe(
			"url(#scg-arrowhead-lastMove)",
		);
		expect(els[0].getAttribute("stroke-dasharray")).toBeNull();
	});

	it("applies host brush overrides to shape stroke and arrowhead fill", () => {
		setup({
			fen: "8/8/8/8/8/8/8/8",
			animation: { enabled: false },
			drawable: {
				enabled: true,
				shapes: [{ orig: "a1", dest: "h8", brush: "engine" }],
				brushes: { engine: { color: "#123456" } },
			},
		});
		const line = host.querySelector(".scg-shapes line");
		// A concrete override color replaces the var() reference (jsdom
		// serializes the hex as rgb).
		expect(line?.getAttribute("style")).toContain("rgb(18, 52, 86)");
		const markerPath = host.querySelector("#scg-arrowhead-engine path");
		expect(markerPath?.getAttribute("style")).toContain("rgb(18, 52, 86)");
	});

	it("per-shape color overrides the brush color but keeps brush dash", () => {
		setup({
			fen: "8/8/8/8/8/8/8/8",
			animation: { enabled: false },
			drawable: {
				enabled: true,
				shapes: [{ orig: "a1", dest: "h8", brush: "engine", color: "#ff8800" }],
			},
		});
		const line = host.querySelector(".scg-shapes line");
		expect(line?.getAttribute("style")).toContain("rgb(255, 136, 0)");
		expect(line?.getAttribute("marker-end")).toBe("url(#scg-arrowhead-engine)");
		expect(line?.getAttribute("stroke-dasharray")).toBe("0.18 0.14");
	});

	it("hides the layer with visible: false", () => {
		setup({
			fen: "8/8/8/8/8/8/8/8",
			animation: { enabled: false },
			drawable: {
				enabled: true,
				visible: false,
				shapes: [{ orig: "e4", brush: "green" }],
			},
		});
		expect(host.querySelector(".scg-shapes")).toBeNull();
	});

	it("right-drag draws an arrow and fires onChange", () => {
		setup({
			fen: "8/8/8/8/8/8/8/8",
			animation: { enabled: false },
			drawable: { enabled: true, onChange },
		});
		pointer("pointerdown", squareEl("e4"));
		elementFromPoint.mockReturnValue(squareEl("e6"));
		window.dispatchEvent(
			new MouseEvent("pointermove", {
				bubbles: true,
				clientX: 10,
				clientY: 10,
			}),
		);
		window.dispatchEvent(new MouseEvent("pointerup", { bubbles: true }));
		expect(onChange).toHaveBeenCalledTimes(1);
		expect(onChange).toHaveBeenCalledWith([
			{ orig: "e4", dest: "e6", brush: "green" },
		]);
		// The completed shape stays visible (override until the host echo).
		expect(shapeEls()).toHaveLength(1);
	});

	it("right-click without drag draws a circle", () => {
		setup({
			fen: "8/8/8/8/8/8/8/8",
			animation: { enabled: false },
			drawable: { enabled: true, onChange },
		});
		pointer("pointerdown", squareEl("e4"));
		window.dispatchEvent(new MouseEvent("pointerup", { bubbles: true }));
		expect(onChange).toHaveBeenCalledWith([{ orig: "e4", brush: "green" }]);
		const circle = host.querySelector(".scg-shapes circle");
		expect(circle).not.toBeNull();
		// e4 in white orientation: center (0.5, 0.5) in the -4..4 viewBox.
		expect(circle?.getAttribute("cx")).toBe("0.5");
		expect(circle?.getAttribute("cy")).toBe("0.5");
	});

	it("re-drawing the same endpoints erases the shape", () => {
		setup({
			fen: "8/8/8/8/8/8/8/8",
			animation: { enabled: false },
			drawable: {
				enabled: true,
				shapes: [{ orig: "e4", dest: "e6", brush: "green" }],
				onChange,
			},
		});
		pointer("pointerdown", squareEl("e4"));
		elementFromPoint.mockReturnValue(squareEl("e6"));
		window.dispatchEvent(
			new MouseEvent("pointermove", {
				bubbles: true,
				clientX: 10,
				clientY: 10,
			}),
		);
		window.dispatchEvent(new MouseEvent("pointerup", { bubbles: true }));
		expect(onChange).toHaveBeenCalledWith([]);
		expect(shapeEls()).toHaveLength(0);
	});

	it("re-drawing with a different brush re-colors the shape", () => {
		setup({
			fen: "8/8/8/8/8/8/8/8",
			animation: { enabled: false },
			drawable: {
				enabled: true,
				shapes: [{ orig: "e4", dest: "e6", brush: "green" }],
				onChange,
			},
		});
		pointer("pointerdown", squareEl("e4"), { button: 2, shiftKey: true });
		elementFromPoint.mockReturnValue(squareEl("e6"));
		window.dispatchEvent(
			new MouseEvent("pointermove", {
				bubbles: true,
				clientX: 10,
				clientY: 10,
			}),
		);
		window.dispatchEvent(new MouseEvent("pointerup", { bubbles: true }));
		expect(onChange).toHaveBeenCalledWith([
			{ orig: "e4", dest: "e6", brush: "red" },
		]);
		const line = host.querySelector(".scg-shapes line");
		expect(line?.getAttribute("style")).toContain("--scg-brush-red");
	});

	it("host echo replaces the override without duplicating shapes", async () => {
		const setConfig = setup({
			fen: "8/8/8/8/8/8/8/8",
			animation: { enabled: false },
			drawable: { enabled: true, onChange },
		});
		pointer("pointerdown", squareEl("e4"));
		elementFromPoint.mockReturnValue(squareEl("e6"));
		window.dispatchEvent(
			new MouseEvent("pointermove", {
				bubbles: true,
				clientX: 10,
				clientY: 10,
			}),
		);
		window.dispatchEvent(new MouseEvent("pointerup", { bubbles: true }));
		const echoed = onChange.mock.calls[0]?.[0] as DrawShape[];
		setConfig({ drawable: { enabled: true, onChange, shapes: echoed } });
		await tick();
		expect(shapeEls()).toHaveLength(1);
	});

	it("host echo via reconcile patch replaces the override", async () => {
		const setConfig = setup({
			fen: "8/8/8/8/8/8/8/8",
			animation: { enabled: false },
			drawable: { enabled: true, onChange, shapes: [] },
		});
		pointer("pointerdown", squareEl("e4"));
		window.dispatchEvent(new MouseEvent("pointerup", { bubbles: true }));
		expect(shapeEls()).toHaveLength(1);
		// The GUI reconciles config objects, which patches arrays in place —
		// the drawable.shapes property reference never changes. The override
		// must still yield to the host's shapes.
		setConfig(
			reconcile({
				fen: "8/8/8/8/8/8/8/8",
				animation: { enabled: false },
				drawable: {
					enabled: true,
					onChange,
					shapes: [{ orig: "d4", brush: "red" }],
				},
			}),
		);
		await tick();
		expect(shapeEls()).toHaveLength(1);
		expect(
			host.querySelector(".scg-shapes circle")?.getAttribute("style"),
		).toContain("--scg-brush-red");
	});

	it("navigating to an untagged move clears the drawn shapes", async () => {
		const setConfig = setup({
			fen: "8/8/8/8/8/8/8/8",
			animation: { enabled: false },
			drawable: { enabled: true, onChange, shapes: [] },
		});
		pointer("pointerdown", squareEl("e4"));
		window.dispatchEvent(new MouseEvent("pointerup", { bubbles: true }));
		expect(shapeEls()).toHaveLength(1);
		// The host echoes the drawn tags back (as handleDrawingChange does),
		// then the user navigates to a move without drawings.
		setConfig(
			reconcile({
				fen: "8/8/8/8/8/8/8/8",
				animation: { enabled: false },
				drawable: {
					enabled: true,
					onChange,
					shapes: [{ orig: "e4", brush: "green" }],
				},
			}),
		);
		await tick();
		expect(shapeEls()).toHaveLength(1);
		setConfig(
			reconcile({
				fen: "8/8/8/8/8/8/8/8",
				animation: { enabled: false },
				drawable: { enabled: true, onChange, shapes: [] },
			}),
		);
		await tick();
		expect(shapeEls()).toHaveLength(0);
	});

	it("flips shape coordinates with orientation", () => {
		setup({
			fen: "8/8/8/8/8/8/8/8",
			animation: { enabled: false },
			orientation: "black",
			drawable: {
				enabled: true,
				shapes: [{ orig: "a1", dest: "h8", brush: "green" }],
			},
		});
		const line = host.querySelector(".scg-shapes line");
		// Black orientation mirrors the board: a1 sits top-right (+3.5, -3.5),
		// h8 bottom-left (-3.5, 3.5); the tip is pulled back by 10/64.
		expect(line?.getAttribute("x1")).toBe("3.5");
		expect(line?.getAttribute("y1")).toBe("-3.5");
		expect(Number(line?.getAttribute("x2"))).toBeCloseTo(-(3.5 - 0.110485), 5);
		expect(Number(line?.getAttribute("y2"))).toBeCloseTo(3.5 - 0.110485, 5);
	});

	it("draws circles on idle right-click in heumas mode", () => {
		setup({
			fen: "8/8/8/8/8/8/8/8",
			animation: { enabled: false },
			inputMode: "heumas",
			heumas: {
				suggest: () => [],
				holdThresholdMs: 10,
			},
			drawable: { enabled: true, onChange },
		});
		pointer("pointerdown", squareEl("e4"));
		window.dispatchEvent(new MouseEvent("pointerup", { bubbles: true }));
		expect(onChange).toHaveBeenCalledWith([{ orig: "e4", brush: "green" }]);
		const circle = host.querySelector(".scg-shapes circle");
		expect(circle).not.toBeNull();
	});

	it("reserves right-click for cycling during a heumas hold-preview", async () => {
		const dests: Dests = new Map([["e3", ["d4", "e4", "f4"]]]);
		setup({
			fen: "8/8/8/8/3p4/4P3/8/8",
			animation: { enabled: false },
			movable: { color: "white", dests },
			inputMode: "heumas",
			heumas: {
				suggest: createMockSuggester(() => dests),
				holdThresholdMs: 10,
			},
			drawable: { enabled: true, onChange },
		});
		// Hold into the preview; the highlight proves the hold-preview is up.
		pointer("pointerdown", squareEl("e3"), { button: 0 });
		await new Promise((resolve) => setTimeout(resolve, 30));
		expect(squareEl("d4").classList.contains("heumas-dest")).toBe(true);
		// Right-click during the preview draws nothing (cycling owns the gesture).
		pointer("pointerdown", squareEl("e4"));
		window.dispatchEvent(new MouseEvent("pointerup", { bubbles: true }));
		expect(onChange).not.toHaveBeenCalled();
		expect(shapeEls()).toHaveLength(0);
	});

	it("does not draw in heumas mode when viewOnly", () => {
		setup({
			fen: "8/8/8/8/8/8/8/8",
			animation: { enabled: false },
			inputMode: "heumas",
			viewOnly: true,
			heumas: {
				suggest: () => [],
				holdThresholdMs: 10,
			},
			drawable: { enabled: true, onChange },
		});
		pointer("pointerdown", squareEl("e4"));
		window.dispatchEvent(new MouseEvent("pointerup", { bubbles: true }));
		expect(onChange).not.toHaveBeenCalled();
		expect(shapeEls()).toHaveLength(0);
	});

	it("does not draw in viewOnly mode", () => {
		setup({
			fen: "8/8/8/8/8/8/8/8",
			animation: { enabled: false },
			viewOnly: true,
			drawable: { enabled: true, onChange },
		});
		pointer("pointerdown", squareEl("e4"));
		window.dispatchEvent(new MouseEvent("pointerup", { bubbles: true }));
		expect(onChange).not.toHaveBeenCalled();
	});

	it("does not draw when drawable is not enabled", () => {
		setup({
			fen: "8/8/8/8/8/8/8/8",
			animation: { enabled: false },
			drawable: { onChange },
		});
		pointer("pointerdown", squareEl("e4"));
		window.dispatchEvent(new MouseEvent("pointerup", { bubbles: true }));
		expect(onChange).not.toHaveBeenCalled();
	});

	it("left-button presses never draw", () => {
		setup({
			fen: "8/8/8/8/8/8/8/8",
			animation: { enabled: false },
			drawable: { enabled: true, onChange },
		});
		pointer("pointerdown", squareEl("e4"), { button: 0 });
		window.dispatchEvent(
			new MouseEvent("pointerup", { bubbles: true, button: 0 }),
		);
		expect(onChange).not.toHaveBeenCalled();
	});

	it("releasing off-board discards the gesture", () => {
		setup({
			fen: "8/8/8/8/8/8/8/8",
			animation: { enabled: false },
			drawable: { enabled: true, onChange },
		});
		pointer("pointerdown", squareEl("e4"));
		elementFromPoint.mockReturnValue(null);
		window.dispatchEvent(
			new MouseEvent("pointermove", {
				bubbles: true,
				clientX: 900,
				clientY: 900,
			}),
		);
		window.dispatchEvent(new MouseEvent("pointerup", { bubbles: true }));
		expect(onChange).not.toHaveBeenCalled();
		expect(shapeEls()).toHaveLength(0);
	});

	it("renders customSvg autoShapes as positioned 0-100 boxes", () => {
		setup({
			fen: "8/8/8/8/8/8/8/8",
			animation: { enabled: false },
			drawable: {
				enabled: true,
				autoShapes: [
					{ orig: "e4", customSvg: '<circle cx="50" cy="50" r="40"/>' },
				],
			},
		});
		// No arrow/circle fallback: the shape renders in the custom layer only
		// (any circle under `.scg-shapes` belongs to the badge fragment itself).
		expect(
			host.querySelectorAll(
				".scg-auto-shapes circle, .scg-auto-shapes line, .scg-user-shapes circle, .scg-user-shapes line",
			),
		).toHaveLength(0);
		const box = host.querySelector(".scg-custom-shapes svg");
		expect(box).not.toBeNull();
		// e4 center is (0.5, 0.5); the box anchors the square's top-left corner.
		expect(box?.parentElement?.getAttribute("transform")).toBe(
			"translate(0 0)",
		);
		expect(box?.getAttribute("width")).toBe("1");
		expect(box?.getAttribute("height")).toBe("1");
		expect(box?.getAttribute("viewBox")).toBe("0 0 100 100");
		expect(box?.getAttribute("style")?.replace(/\s/g, "")).toContain(
			"overflow:visible",
		);
		expect(box?.innerHTML).toContain('cx="50"');
	});

	it("anchors customSvg boxes at the square's top-left for both orientations", () => {
		setup({
			fen: "8/8/8/8/8/8/8/8",
			animation: { enabled: false },
			orientation: "black",
			drawable: {
				enabled: true,
				autoShapes: [{ orig: "a1", customSvg: "<path d='M0 0h100'/>" }],
			},
		});
		const box = host.querySelector(".scg-custom-shapes svg");
		// Black pov mirrors the board: a1 center is (3.5, -3.5), top-left (3, -4).
		expect(box?.parentElement?.getAttribute("transform")).toBe(
			"translate(3 -4)",
		);
	});

	it("keeps customSvg shapes out of brush rendering and onChange", () => {
		setup({
			fen: "8/8/8/8/8/8/8/8",
			animation: { enabled: false },
			drawable: {
				enabled: true,
				onChange,
				shapes: [{ orig: "d4", customSvg: "<g/>" }],
			},
		});
		// User-supplied customSvg shapes render in the custom layer too...
		expect(host.querySelectorAll(".scg-custom-shapes svg")).toHaveLength(1);
		// ...and never leak into the drawable gesture pipeline.
		pointer("pointerdown", squareEl("d4"));
		window.dispatchEvent(new MouseEvent("pointerup", { bubbles: true }));
		expect(onChange).toHaveBeenCalledWith([{ orig: "d4", brush: "green" }]);
	});

	it("customSvg shapes paint above arrows and circles", () => {
		setup({
			fen: "8/8/8/8/8/8/8/8",
			animation: { enabled: false },
			drawable: {
				enabled: true,
				shapes: [{ orig: "a1", dest: "h8", brush: "green" }],
				autoShapes: [{ orig: "e4", customSvg: "<g/>" }],
			},
		});
		const groups = [...host.querySelectorAll(".scg-shapes > g")].map((g) =>
			g.getAttribute("class"),
		);
		expect(groups).toEqual([
			"scg-auto-shapes",
			"scg-user-shapes",
			"scg-custom-shapes",
		]);
	});
});
