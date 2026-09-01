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
import { createMockSuggester } from "../src/heumasMock";
import type { BoardConfig, Dests } from "../src/types";

const waitMs = (ms: number) =>
	new Promise<void>((resolve) => setTimeout(resolve, ms));

// White pawn e3, black pawn d4, white to move.
const POSITION = "8/8/8/8/3p4/4P3/8/8";

// e3 pawn: capture on d4 ranks first, then quiet e4/f4 in board order.
const DESTS: Dests = new Map([["e3", ["d4", "e4", "f4"]]]);

const FIVE_DESTS: Dests = new Map([["e3", ["g4", "h4", "d4", "e4", "f4"]]]);

function pointer(type: string, target: Element, opts: MouseEventInit = {}) {
	target.dispatchEvent(
		new MouseEvent(type, {
			bubbles: true,
			cancelable: true,
			button: 0,
			...opts,
		}),
	);
}

describe("heumas input mode", () => {
	let host: HTMLElement;
	let onMove: Mock<(orig: string, dest: string, meta: unknown) => void>;

	beforeEach(() => {
		host = document.createElement("div");
		document.body.appendChild(host);
		onMove = vi.fn();
	});

	afterEach(() => {
		host.remove();
	});

	function setup(dests: Dests = DESTS, maxSuggestions?: number): void {
		const [store] = createStore<BoardConfig>({
			fen: POSITION,
			inputMode: "heumas",
			turnColor: "white",
			animation: { enabled: false },
			movable: { color: "white", dests },
			heumas: {
				suggest: createMockSuggester(() => dests),
				holdThresholdMs: 10,
				maxSuggestions,
			},
			events: { move: onMove },
		});
		render(() => <Board config={store} />, host);
	}

	function board(): HTMLElement {
		const el = host.querySelector(".scg-board");
		if (!el) throw new Error("missing board");
		return el as HTMLElement;
	}

	function squareEl(sq: string): HTMLElement {
		const el = host.querySelector(`.scg-square[data-square="${sq}"]`);
		if (!el) throw new Error(`missing square ${sq}`);
		return el as HTMLElement;
	}

	function release(): void {
		window.dispatchEvent(new MouseEvent("pointerup", { bubbles: true }));
	}

	it("(a) fast tap plays the best suggestion instantly", () => {
		setup();
		pointer("pointerdown", squareEl("e3"));
		expect(onMove).not.toHaveBeenCalled(); // nothing before release

		release();
		expect(onMove).toHaveBeenCalledWith("e3", "d4", {
			premove: false,
			predrop: false,
			captured: { role: "pawn", color: "black" },
		});
	});

	it("(b) hold past the threshold shows the preview without moving", async () => {
		setup();
		pointer("pointerdown", squareEl("e3"));
		await waitMs(50); // holdThresholdMs = 10
		expect(onMove).not.toHaveBeenCalled();
		expect(squareEl("d4").classList.contains("heumas-dest")).toBe(true);
		expect(squareEl("e3").classList.contains("heumas-lifted")).toBe(true);

		release(); // preview confirm
		expect(onMove).toHaveBeenCalledTimes(1);
	});

	it("(c) right-click cycles suggestions during the preview", async () => {
		setup();
		pointer("pointerdown", squareEl("e3"));
		await waitMs(50);
		expect(squareEl("d4").classList.contains("heumas-dest")).toBe(true);

		board().dispatchEvent(
			new MouseEvent("contextmenu", { bubbles: true, cancelable: true }),
		);
		expect(squareEl("d4").classList.contains("heumas-dest")).toBe(false);
		expect(squareEl("e4").classList.contains("heumas-dest")).toBe(true);
		expect(onMove).not.toHaveBeenCalled();
	});

	it("(d) hold + cycle + release confirms the right suggestion", async () => {
		setup();
		pointer("pointerdown", squareEl("e3"));
		await waitMs(50);
		board().dispatchEvent(
			new MouseEvent("contextmenu", { bubbles: true, cancelable: true }),
		);
		release();
		expect(onMove).toHaveBeenCalledWith("e3", "e4", {
			premove: false,
			predrop: false,
			captured: undefined,
		});
	});

	it("(e) hold + drag past the distance falls back to plain cg drag", async () => {
		setup();
		const elementFromPoint = vi.fn((_x: number, _y: number): Element | null =>
			squareEl("e4"),
		);
		document.elementFromPoint = elementFromPoint;
		pointer("pointerdown", squareEl("e3"));
		await waitMs(50); // preview is up
		expect(squareEl("d4").classList.contains("heumas-dest")).toBe(true);

		window.dispatchEvent(
			new MouseEvent("pointermove", {
				bubbles: true,
				cancelable: true,
				clientX: 200,
				clientY: 100,
			}),
		);
		// Heumas discarded: preview highlights gone, plain drag underway.
		expect(squareEl("d4").classList.contains("heumas-dest")).toBe(false);
		expect(onMove).not.toHaveBeenCalled();
		expect(
			host.querySelector('.scg-piece.ghost[data-square="e3"]'),
		).not.toBeNull();

		window.dispatchEvent(
			new MouseEvent("pointerup", {
				bubbles: true,
				clientX: 200,
				clientY: 100,
			}),
		);
		// The move went through the cg drop path, not the suggestion path.
		expect(onMove).toHaveBeenCalledWith("e3", "e4", {
			premove: false,
			predrop: false,
			captured: undefined,
		});
		expect(onMove).toHaveBeenCalledTimes(1);
		delete (document as unknown as { elementFromPoint?: unknown })
			.elementFromPoint;
	});

	it("square query highlights the suggested source piece", async () => {
		setup();
		pointer("pointerdown", squareEl("d4")); // pressed a target square
		await waitMs(50);
		expect(squareEl("e3").classList.contains("heumas-source")).toBe(true);
		expect(squareEl("d4").classList.contains("heumas-dest")).toBe(true);

		release();
		expect(onMove).toHaveBeenCalledWith("e3", "d4", {
			premove: false,
			predrop: false,
			captured: { role: "pawn", color: "black" },
		});
	});

	it("no-ops when the suggester returns nothing", async () => {
		setup(new Map());
		pointer("pointerdown", squareEl("e3"));
		await waitMs(50);
		expect(squareEl("d4").classList.contains("heumas-dest")).toBe(false);
		expect(squareEl("e4").classList.contains("heumas-dest")).toBe(false);
		release();
		expect(onMove).not.toHaveBeenCalled();
	});

	it("always prevents the context menu in heumas mode", () => {
		setup();
		const ev = new MouseEvent("contextmenu", {
			bubbles: true,
			cancelable: true,
		});
		const spy = vi.spyOn(ev, "preventDefault");
		squareEl("a1").dispatchEvent(ev);
		expect(spy).toHaveBeenCalledTimes(1);
		expect(onMove).not.toHaveBeenCalled();
	});

	it("Escape cancels the preview", async () => {
		setup();
		pointer("pointerdown", squareEl("e3"));
		await waitMs(50);
		expect(squareEl("d4").classList.contains("heumas-dest")).toBe(true);
		window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
		expect(squareEl("d4").classList.contains("heumas-dest")).toBe(false);
		release();
		expect(onMove).not.toHaveBeenCalled();
	});

	it("caps cycling at maxSuggestions", async () => {
		setup(FIVE_DESTS, 3);
		pointer("pointerdown", squareEl("e3"));
		await waitMs(50);
		expect(squareEl("d4").classList.contains("heumas-dest")).toBe(true);
		const contextmenu = () =>
			board().dispatchEvent(
				new MouseEvent("contextmenu", { bubbles: true, cancelable: true }),
			);
		contextmenu();
		expect(squareEl("e4").classList.contains("heumas-dest")).toBe(true);
		contextmenu();
		expect(squareEl("f4").classList.contains("heumas-dest")).toBe(true);
		contextmenu(); // wraps to the first suggestion
		expect(squareEl("d4").classList.contains("heumas-dest")).toBe(true);
	});
});

// Heumas moves must be event-identical to cg user moves: both events.move and
// movable.events.after fire (host wrappers typically listen to only one).
describe("heumas event parity with cg moves", () => {
	let host: HTMLElement;
	let onMove: Mock<(orig: string, dest: string, meta: unknown) => void>;
	let onAfter: Mock<(orig: string, dest: string, meta: unknown) => void>;
	let onPromotion: Mock<(orig: string, dest: string) => void>;

	beforeEach(() => {
		host = document.createElement("div");
		document.body.appendChild(host);
		onMove = vi.fn();
		onAfter = vi.fn();
		onPromotion = vi.fn();
	});

	afterEach(() => {
		host.remove();
	});

	function setup(dests: Dests, fen: string): void {
		const [store] = createStore<BoardConfig>({
			fen,
			inputMode: "heumas",
			turnColor: "white",
			animation: { enabled: false },
			movable: {
				color: "white",
				dests,
				events: { after: onAfter },
			},
			heumas: {
				suggest: createMockSuggester(() => dests),
				holdThresholdMs: 10,
			},
			events: { move: onMove, promotion: onPromotion },
		});
		render(() => <Board config={store} />, host);
	}

	function squareEl(sq: string): HTMLElement {
		const el = host.querySelector(`.scg-square[data-square="${sq}"]`);
		if (!el) throw new Error(`missing square ${sq}`);
		return el as HTMLElement;
	}

	function release(): void {
		window.dispatchEvent(new MouseEvent("pointerup", { bubbles: true }));
	}

	it("tap fires movable.events.after with the same metadata as events.move", () => {
		setup(DESTS, POSITION);
		pointer("pointerdown", squareEl("e3"));
		release();
		const meta = {
			premove: false,
			predrop: false,
			captured: { role: "pawn", color: "black" },
		};
		expect(onMove).toHaveBeenCalledTimes(1);
		expect(onAfter).toHaveBeenCalledTimes(1);
		expect(onAfter).toHaveBeenCalledWith("e3", "d4", meta);
		expect(onMove).toHaveBeenCalledWith("e3", "d4", meta);
	});

	it("hold + cycle + release fires after with the cycled suggestion", async () => {
		setup(DESTS, POSITION);
		pointer("pointerdown", squareEl("e3"));
		await waitMs(50);
		squareEl("e3")
			.closest(".scg-board")
			?.dispatchEvent(
				new MouseEvent("contextmenu", { bubbles: true, cancelable: true }),
			);
		release();
		expect(onAfter).toHaveBeenCalledWith("e3", "e4", {
			premove: false,
			predrop: false,
			captured: undefined,
		});
	});

	it("promotion tap fires events.promotion but not movable.events.after", () => {
		setup(new Map([["a7", ["a8"]]]), "8/P7/8/8/8/8/8/8");
		pointer("pointerdown", squareEl("a7"));
		release();
		expect(onPromotion).toHaveBeenCalledWith("a7", "a8");
		expect(onMove).not.toHaveBeenCalled();
		expect(onAfter).not.toHaveBeenCalled();
	});
});
