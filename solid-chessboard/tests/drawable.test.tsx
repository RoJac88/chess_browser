import { createStore } from "solid-js/store";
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
import type { BoardConfig, DrawShape } from "../src/types";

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

	function setup(config: BoardConfig): (patch: Partial<BoardConfig>) => void {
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
		expect(circle?.getAttribute("stroke")).toBe("#15781B");
		const line = host.querySelector(".scg-shapes line");
		expect(line?.getAttribute("stroke")).toBe("#882020");
		expect(line?.getAttribute("marker-end")).toBe("url(#scg-arrowhead-red)");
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
		expect(line?.getAttribute("stroke")).toBe("#882020");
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

	it("does not draw in heumas mode (right-click cycles)", () => {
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
});
