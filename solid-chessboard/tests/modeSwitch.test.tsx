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

const tick = () => new Promise<void>((resolve) => setTimeout(resolve, 0));
const waitMs = (ms: number) =>
	new Promise<void>((resolve) => setTimeout(resolve, ms));

// White pawn e3, black pawn d4, white to move.
const POSITION = "8/8/8/8/3p4/4P3/8/8";
const DESTS: Dests = new Map([["e3", ["d4", "e4", "f4"]]]);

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

describe("input mode switching", () => {
	let host: HTMLElement;
	let onMove: Mock<(orig: string, dest: string, meta: unknown) => void>;
	let onSelect: Mock<(square: string | undefined) => void>;
	let setConfig: (patch: Partial<BoardConfig>) => void;

	beforeEach(() => {
		host = document.createElement("div");
		document.body.appendChild(host);
		onMove = vi.fn();
		onSelect = vi.fn();
	});

	afterEach(() => {
		host.remove();
	});

	function setup(): void {
		const [store, setStore] = createStore<BoardConfig>({
			fen: POSITION,
			inputMode: "cg",
			turnColor: "white",
			animation: { enabled: false },
			movable: { color: "white", dests: DESTS },
			heumas: {
				suggest: createMockSuggester(() => DESTS),
				holdThresholdMs: 30,
			},
			events: { move: onMove, select: onSelect },
		});
		render(() => <Board config={store} />, host);
		setConfig = setStore;
	}

	function squareEl(sq: string): HTMLElement {
		const el = host.querySelector(`.scg-square[data-square="${sq}"]`);
		if (!el) throw new Error(`missing square ${sq}`);
		return el as HTMLElement;
	}

	function release(): void {
		window.dispatchEvent(new MouseEvent("pointerup", { bubbles: true }));
	}

	async function switchTo(mode: "cg" | "heumas"): Promise<void> {
		setConfig({ inputMode: mode });
		await tick();
	}

	it("cg → heumas clears the selection and heumas gestures work", async () => {
		setup();
		pointer("pointerdown", squareEl("e3"));
		release();
		expect(squareEl("e3").classList.contains("selected")).toBe(true);

		await switchTo("heumas");
		expect(squareEl("e3").classList.contains("selected")).toBe(false);

		// Clean handoff: square query on a target square still classifies.
		pointer("pointerdown", squareEl("e4")); // empty square
		await waitMs(100);
		expect(squareEl("e3").classList.contains("heumas-source")).toBe(true);
		window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
		release();
		expect(onMove).not.toHaveBeenCalled();
	});

	it("heumas → cg clears the preview and restores cg behavior", async () => {
		setup();
		await switchTo("heumas");
		pointer("pointerdown", squareEl("e3"));
		await waitMs(100);
		expect(squareEl("d4").classList.contains("heumas-dest")).toBe(true);

		await switchTo("cg");
		expect(squareEl("d4").classList.contains("heumas-dest")).toBe(false);
		expect(squareEl("e3").classList.contains("heumas-lifted")).toBe(false);

		release(); // stale gesture: nothing confirms
		expect(onMove).not.toHaveBeenCalled();

		// cg selection works again.
		pointer("pointerdown", squareEl("e3"));
		release();
		expect(squareEl("e3").classList.contains("selected")).toBe(true);

		// Right-click is no longer heumas cycling / unconditionally prevented.
		const ev = new MouseEvent("contextmenu", {
			bubbles: true,
			cancelable: true,
		});
		const spy = vi.spyOn(ev, "preventDefault");
		squareEl("a1").dispatchEvent(ev);
		expect(spy).not.toHaveBeenCalled();
	});

	it("switching mid-cg-drag leaves no stuck drag state", async () => {
		setup();
		pointer("pointerdown", squareEl("e3")); // selects + arms the drag
		expect(squareEl("e3").classList.contains("selected")).toBe(true);

		await switchTo("heumas");
		expect(squareEl("e3").classList.contains("selected")).toBe(false);

		window.dispatchEvent(
			new MouseEvent("pointermove", {
				bubbles: true,
				cancelable: true,
				clientX: 200,
				clientY: 100,
			}),
		);
		expect(host.querySelector(".scg-piece.ghost")).toBeNull();
		release();
		expect(onMove).not.toHaveBeenCalled();
		expect(host.querySelector('.scg-piece[data-square="e3"]')).not.toBeNull();
	});

	it("switching mid-heumas-press cancels the pending hold timer", async () => {
		setup();
		await switchTo("heumas");
		pointer("pointerdown", squareEl("e3"));
		await switchTo("cg"); // before holdThresholdMs
		await waitMs(100); // the timer must never fire
		expect(squareEl("d4").classList.contains("heumas-dest")).toBe(false);
		release();
		expect(onMove).not.toHaveBeenCalled();
	});

	it("switching mid-heumas-preview discards the confirmation", async () => {
		setup();
		await switchTo("heumas");
		pointer("pointerdown", squareEl("e3"));
		await waitMs(100); // preview is up
		await switchTo("cg");
		release();
		expect(onMove).not.toHaveBeenCalled();
	});

	it("programmatic reset does not emit events.select", async () => {
		setup();
		pointer("pointerdown", squareEl("e3"));
		release();
		expect(onSelect).toHaveBeenCalledTimes(1); // the selection itself

		await switchTo("heumas");
		expect(onSelect).toHaveBeenCalledTimes(1); // silent programmatic reset
	});

	it("survives rapid toggling in both directions", async () => {
		setup();
		await switchTo("heumas");
		await switchTo("cg");
		await switchTo("heumas");
		await switchTo("cg");

		pointer("pointerdown", squareEl("e3"));
		release();
		expect(squareEl("e3").classList.contains("selected")).toBe(true);

		await switchTo("heumas");
		pointer("pointerdown", squareEl("e3"));
		release();
		expect(onMove).toHaveBeenCalledWith("e3", "d4", {
			premove: false,
			predrop: false,
			captured: { role: "pawn", color: "black" },
		});
	});

	it("heumas mode without a heumas config degrades to no-ops", async () => {
		const [store] = createStore<BoardConfig>({
			fen: POSITION,
			inputMode: "heumas",
			turnColor: "white",
			animation: { enabled: false },
			movable: { color: "white", dests: DESTS },
			events: { move: onMove },
		});
		render(() => <Board config={store} />, host);

		pointer("pointerdown", squareEl("e3"));
		await waitMs(100);
		expect(squareEl("d4").classList.contains("heumas-dest")).toBe(false);
		release();
		expect(onMove).not.toHaveBeenCalled();
	});
});
