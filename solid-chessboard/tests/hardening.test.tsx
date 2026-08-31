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
import type { BoardApi } from "../src/interaction";
import type { BoardConfig, Dests } from "../src/types";

const tick = () => new Promise<void>((resolve) => setTimeout(resolve, 0));
const waitMs = (ms: number) =>
	new Promise<void>((resolve) => setTimeout(resolve, ms));

const START_FEN = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
const START_PLACEMENT = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR";
const AFTER_E4_PLACEMENT = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR";

// One legal destination per mover for a short opening: e4 e5 Nf3 Nc6 Bc4 Nf6.
const GAME_DESTS: Dests = new Map([
	["e2", ["e4"]],
	["e7", ["e5"]],
	["g1", ["f3"]],
	["b8", ["c6"]],
	["f1", ["c4"]],
	["g8", ["f6"]],
]);

const GAME_MOVES: Array<[string, string]> = [
	["e2", "e4"],
	["e7", "e5"],
	["g1", "f3"],
	["b8", "c6"],
	["f1", "c4"],
	["g8", "f6"],
];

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

describe("phase 8 hardening", () => {
	let host: HTMLElement;
	let onMove: Mock<(orig: string, dest: string, meta: unknown) => void>;
	let animateSpy: ReturnType<typeof vi.fn>;
	let api: BoardApi | undefined;
	let setConfig: (patch: Partial<BoardConfig>) => void;

	beforeEach(() => {
		host = document.createElement("div");
		document.body.appendChild(host);
		onMove = vi.fn();
		animateSpy = vi.fn(() => ({ cancel: () => {} }));
		(Element.prototype as unknown as { animate: unknown }).animate = animateSpy;
	});

	afterEach(() => {
		delete (Element.prototype as unknown as { animate?: unknown }).animate;
		vi.restoreAllMocks();
		host?.remove();
	});

	function setup(config: BoardConfig): void {
		const [store, setStore] = createStore<BoardConfig>(config);
		render(
			() => (
				<Board
					config={store}
					ref={(a) => {
						api = a;
					}}
				/>
			),
			host,
		);
		setConfig = setStore;
	}

	function boardEl(): HTMLElement {
		const el = host.querySelector(".scg-board");
		if (!el) throw new Error("missing board");
		return el as HTMLElement;
	}

	function squareEl(sq: string): HTMLElement {
		const el = host.querySelector(`.scg-square[data-square="${sq}"]`);
		if (!el) throw new Error(`missing square ${sq}`);
		return el as HTMLElement;
	}

	function pieceMap(): Map<string, HTMLElement> {
		const map = new Map<string, HTMLElement>();
		for (const el of host.querySelectorAll<HTMLElement>(".scg-piece")) {
			const sq = el.dataset.square;
			if (
				sq &&
				!el.classList.contains("fading") &&
				!el.classList.contains("ghost")
			)
				map.set(sq, el);
		}
		return map;
	}

	function release(): void {
		window.dispatchEvent(new MouseEvent("pointerup", { bubbles: true }));
	}

	function baseConfig(mode: "cg" | "heumas"): BoardConfig {
		return {
			fen: START_FEN,
			inputMode: mode,
			turnColor: "white",
			animation: { enabled: false },
			movable: { color: "both", dests: GAME_DESTS },
			heumas: {
				suggest: createMockSuggester(() => GAME_DESTS),
				holdThresholdMs: 10,
			},
			events: { move: onMove },
		};
	}

	it("plays a full game via cg click-click moves", () => {
		setup(baseConfig("cg"));
		for (const [orig, dest] of GAME_MOVES) {
			pointer("pointerdown", squareEl(orig));
			release();
			pointer("pointerdown", squareEl(dest));
			release();
		}
		expect(onMove).toHaveBeenCalledTimes(6);
		const pieces = pieceMap();
		expect(pieces.get("e4")?.className).toContain("white pawn");
		expect(pieces.get("e5")?.className).toContain("black pawn");
		expect(pieces.get("f3")?.className).toContain("white knight");
		expect(pieces.get("c6")?.className).toContain("black knight");
		expect(pieces.get("c4")?.className).toContain("white bishop");
		expect(pieces.get("f6")?.className).toContain("black knight");
		expect(pieces.has("e2")).toBe(false);
		expect(pieces.has("g1")).toBe(false);
	});

	it("plays a full game via heumas taps", () => {
		setup(baseConfig("heumas"));
		for (const [orig, dest] of GAME_MOVES) {
			pointer("pointerdown", squareEl(orig));
			release();
			expect(onMove).toHaveBeenLastCalledWith(orig, dest, {
				premove: false,
				predrop: false,
				captured: undefined,
			});
		}
		expect(onMove).toHaveBeenCalledTimes(6);
		const pieces = pieceMap();
		expect(pieces.get("e4")?.className).toContain("white pawn");
		expect(pieces.get("f6")?.className).toContain("black knight");
		expect(pieces.has("e2")).toBe(false);
	});

	it("flips orientation mid-game without losing pieces or moves", async () => {
		setup(baseConfig("cg"));
		// 1. e4
		pointer("pointerdown", squareEl("e2"));
		release();
		pointer("pointerdown", squareEl("e4"));
		release();

		const e4Pawn = host.querySelector<HTMLElement>(
			'.scg-piece[data-square="e4"]',
		)!;
		setConfig({ orientation: "black" });
		await tick();

		expect(host.querySelector('.scg-piece[data-square="e4"]')).toBe(e4Pawn); // same DOM node
		expect(e4Pawn.style.transform).toBe("translate(300%, 300%)");

		// 1... e5 still plays after the flip.
		pointer("pointerdown", squareEl("e7"));
		release();
		pointer("pointerdown", squareEl("e5"));
		release();
		const pieces = pieceMap();
		expect(pieces.get("e5")).toBeDefined();
		expect(pieces.get("e5")!.style.transform).toBe("translate(300%, 400%)");
		expect(onMove).toHaveBeenCalledTimes(2);
	});

	it("keeps drag bounds frozen when the board resizes mid-drag", () => {
		setup(baseConfig("cg"));
		// jsdom has no elementFromPoint; stub it and restore afterwards.
		const originalElementFromPoint = document.elementFromPoint;
		document.elementFromPoint = vi.fn(() => null);
		const el = boardEl();
		let bounds = {
			left: 0,
			top: 0,
			width: 800,
			height: 800,
			toJSON: () => ({}),
		};
		vi.spyOn(el, "getBoundingClientRect").mockImplementation(
			() => bounds as DOMRect,
		);

		pointer("pointerdown", squareEl("e2"));
		window.dispatchEvent(
			new MouseEvent("pointermove", {
				bubbles: true,
				cancelable: true,
				clientX: 100,
				clientY: 80,
			}),
		);
		const piece = host.querySelector<HTMLElement>(
			'.scg-piece[data-square="e2"]',
		)!;
		expect(piece.style.transform).toBe("translate(50px, 30px)");

		bounds = { left: 0, top: 0, width: 400, height: 400, toJSON: () => ({}) };
		window.dispatchEvent(
			new MouseEvent("pointermove", {
				bubbles: true,
				cancelable: true,
				clientX: 60,
				clientY: 40,
			}),
		);
		// Bounds are captured at drag start: the resized geometry must not
		// apply until the next drag.
		expect(piece.style.transform).toBe("translate(10px, -10px)");
		release(); // finish the gesture so no listeners leak across tests
		document.elementFromPoint = originalElementFromPoint;
	});

	it("BoardApi.getFen reflects optimistic moves (placement only)", () => {
		setup(baseConfig("cg"));
		expect(api?.getFen()).toBe(START_PLACEMENT);
		api?.move("e2", "e4");
		expect(api?.getFen()).toBe(AFTER_E4_PLACEMENT);
	});

	it("BoardApi.move animates and applies promotions", async () => {
		setup({
			...baseConfig("cg"),
			fen: "8/P7/8/8/8/8/8/8 w - - 0 1",
			animation: { enabled: true, duration: 200 },
		});
		api?.move("a7", "a8", "queen");
		await tick(); // animation is queued in a microtask
		expect(animateSpy).toHaveBeenCalledTimes(1);
		expect(api?.getFen()).toBe("Q7/8/8/8/8/8/8/8");
		expect(pieceMap().get("a8")?.className).toContain("queen");
	});

	it("BoardApi.set patches the config; the next props update wins", async () => {
		setup(baseConfig("cg"));
		api?.set({ fen: "8/8/8/8/4P3/8/8/8 w - - 0 1" });
		await tick();
		expect(api?.getFen()).toBe("8/8/8/8/4P3/8/8/8");

		setConfig({
			fen: "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq e3 0 1",
		});
		await tick();
		expect(api?.getFen()).toBe(AFTER_E4_PLACEMENT);
	});

	it("BoardApi.cancelMove discards an active heumas preview", async () => {
		setup(baseConfig("heumas"));
		await tick();
		pointer("pointerdown", squareEl("e2"));
		await waitMs(50); // holdThresholdMs = 10 → preview
		expect(squareEl("e4").classList.contains("heumas-dest")).toBe(true);

		api?.cancelMove();
		expect(squareEl("e4").classList.contains("heumas-dest")).toBe(false);
		release();
		expect(onMove).not.toHaveBeenCalled();
	});
});
