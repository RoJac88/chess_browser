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
import { read } from "../src/fen";
import { createMockSuggester } from "../src/heumasMock";
import type { BoardApi } from "../src/interaction";
import type { BoardConfig, Dests } from "../src/types";

const tick = () => new Promise<void>((resolve) => setTimeout(resolve, 0));
const waitMs = (ms: number) =>
	new Promise<void>((resolve) => setTimeout(resolve, ms));

// White pawn a7, promotion available.
const PROMO_FEN = "8/P7/8/8/8/8/8/8 w - - 0 1";
const PROMO_DESTS: Dests = new Map([["a7", ["a8"]]]);

// Black pawn b2, promotion available.
const BLACK_PROMO_FEN = "8/8/8/8/8/8/1p6/8 b - - 0 1";
const BLACK_PROMO_DESTS: Dests = new Map([["b2", ["b1"]]]);

// White pawn e5, black just played d7-d5: en passant target d6.
const EP_FEN = "rnbqkbnr/ppp1pppp/8/3pP3/8/8/PPPP1PPP/RNBQKBNR w KQkq d6 0 3";
// After exd6 e.p.: pawn on d6 (rank 6), the d5 pawn gone.
const EP_AFTER_FEN =
	"rnbqkbnr/ppp1pppp/3P4/8/8/8/PPPP1PPP/RNBQKBNR b KQkq - 0 3";
const EP_DESTS: Dests = new Map([["e5", ["d6", "e6"]]]);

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

describe("chessground rules interop: promotion & en passant", () => {
	let host: HTMLElement;
	let onMove: Mock<(orig: string, dest: string, meta: unknown) => void>;
	let onPromotion: Mock<(orig: string, dest: string) => void>;

	beforeEach(() => {
		host = document.createElement("div");
		document.body.appendChild(host);
		onMove = vi.fn();
		onPromotion = vi.fn();
	});

	afterEach(() => {
		host.remove();
	});

	function setup(
		config: BoardConfig,
		ref?: (api: BoardApi) => void,
	): (patch: Partial<BoardConfig>) => void {
		const [store, setStore] = createStore<BoardConfig>(config);
		render(() => <Board config={store} ref={ref} />, host);
		return setStore;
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

	it("fires events.promotion (not move) on the drag-drop path", () => {
		const elementFromPoint = vi.fn((_x: number, _y: number): Element | null =>
			squareEl("a8"),
		);
		document.elementFromPoint = elementFromPoint;
		setup({
			fen: PROMO_FEN,
			animation: { enabled: false },
			movable: { color: "white", dests: PROMO_DESTS },
			events: { move: onMove, promotion: onPromotion },
		});
		pointer("pointerdown", squareEl("a7"));
		window.dispatchEvent(
			new MouseEvent("pointermove", {
				bubbles: true,
				cancelable: true,
				clientX: 40,
				clientY: 20,
			}),
		);
		window.dispatchEvent(
			new MouseEvent("pointerup", { bubbles: true, clientX: 40, clientY: 20 }),
		);
		expect(onPromotion).toHaveBeenCalledWith("a7", "a8");
		expect(onMove).not.toHaveBeenCalled();
		// The pawn shows optimistically on the promotion square until the
		// host plays the real move (chessground/lichess flow).
		expect(pieceMap().get("a8")?.className).toContain("pawn");
		delete (document as unknown as { elementFromPoint?: unknown })
			.elementFromPoint;
	});

	it("handles black promotion (rank 1) via click-move", () => {
		setup({
			fen: BLACK_PROMO_FEN,
			turnColor: "black",
			animation: { enabled: false },
			movable: { color: "black", dests: BLACK_PROMO_DESTS },
			events: { move: onMove, promotion: onPromotion },
		});
		pointer("pointerdown", squareEl("b2"));
		release();
		pointer("pointerdown", squareEl("b1"));
		release();
		expect(onPromotion).toHaveBeenCalledWith("b2", "b1");
		expect(onMove).not.toHaveBeenCalled();
		expect(pieceMap().get("b1")?.className).toContain("black pawn");
	});

	it("BoardApi.reset() restores the pawn after a cancelled promotion", () => {
		let api: BoardApi | undefined;
		setup(
			{
				fen: PROMO_FEN,
				animation: { enabled: false },
				movable: { color: "white", dests: PROMO_DESTS },
				events: { move: onMove, promotion: onPromotion },
			},
			(a) => {
				api = a;
			},
		);
		pointer("pointerdown", squareEl("a7"));
		release();
		pointer("pointerdown", squareEl("a8"));
		release();
		expect(pieceMap().get("a8")?.className).toContain("pawn");
		expect(pieceMap().has("a7")).toBe(false);
		api?.reset();
		expect(pieceMap().get("a7")?.className).toContain("pawn");
		expect(pieceMap().has("a8")).toBe(false);
	});

	it("heumas tap promotion routes to events.promotion", () => {
		setup({
			fen: PROMO_FEN,
			inputMode: "heumas",
			turnColor: "white",
			animation: { enabled: false },
			movable: { color: "white", dests: PROMO_DESTS },
			heumas: {
				suggest: createMockSuggester(() => PROMO_DESTS),
				holdThresholdMs: 10,
			},
			events: { move: onMove, promotion: onPromotion },
		});
		pointer("pointerdown", squareEl("a7"));
		release();
		expect(onPromotion).toHaveBeenCalledWith("a7", "a8");
		expect(onMove).not.toHaveBeenCalled();
	});

	it("host echo swaps the promoted pawn; with animation the pawn ghosts", async () => {
		const setConfig = setup({
			fen: PROMO_FEN,
			animation: { enabled: true, duration: 70 },
			movable: { color: "white", dests: PROMO_DESTS },
			events: { move: onMove, promotion: onPromotion },
		});
		pointer("pointerdown", squareEl("a7"));
		release();
		pointer("pointerdown", squareEl("a8"));
		release();
		expect(onPromotion).toHaveBeenCalledTimes(1);

		// Host plays the real move: queen appears on a8.
		setConfig({ fen: "Q7/8/8/8/8/8/8/8 b - - 0 1", lastMove: ["a7", "a8"] });
		await tick();

		const queen = pieceMap().get("a8");
		expect(queen?.className).toContain("queen");
		// Replaced pawn ghosts beneath the queen at the same square
		// (chessground anim parity), then is removed.
		const ghost = host.querySelector('.scg-piece.fading[data-square="a8"]');
		expect(ghost?.className).toContain("pawn");
		await waitMs(200);
		expect(host.querySelector(".scg-piece.fading")).toBeNull();
		expect(pieceMap().get("a8")?.className).toContain("queen");
	});

	it("en passant: captured metadata is undefined and the pawn lingers optimistically", () => {
		const setConfig = setup({
			fen: EP_FEN,
			animation: { enabled: false },
			movable: { color: "white", dests: EP_DESTS },
			events: { move: onMove },
		});
		pointer("pointerdown", squareEl("e5"));
		release();
		pointer("pointerdown", squareEl("d6"));
		release();
		// Chessground parity: nothing sits on the dest — the ep pawn is the
		// host's business, not the board's.
		expect(onMove).toHaveBeenCalledWith("e5", "d6", {
			premove: false,
			predrop: false,
			captured: undefined,
		});
		expect(pieceMap().get("d6")?.className).toContain("white pawn");
		expect(pieceMap().has("d5")).toBe(true); // lingers until the fen echo

		// Host echoes the post-ep position: the captured pawn is removed.
		setConfig({ fen: EP_AFTER_FEN, lastMove: ["e5", "d6"] });
		expect(pieceMap().has("d5")).toBe(false);
		expect(pieceMap().get("d6")?.className).toContain("white pawn");
	});

	it("en passant with animation fades the pawn at its own square", async () => {
		const setConfig = setup({
			fen: EP_FEN,
			animation: { enabled: true, duration: 70 },
			movable: { color: "white", dests: EP_DESTS },
			events: { move: onMove },
		});
		pointer("pointerdown", squareEl("e5"));
		release();
		pointer("pointerdown", squareEl("d6"));
		release();
		setConfig({ fen: EP_AFTER_FEN, lastMove: ["e5", "d6"] });
		await tick();

		// Ghost renders at the captured pawn's square (d5), never at the dest.
		const ghost = host.querySelector('.scg-piece.fading[data-square="d5"]');
		expect(ghost?.className).toContain("black pawn");
		expect(
			host.querySelector('.scg-piece.fading[data-square="d6"]'),
		).toBeNull();
		// The capturing pawn keeps its node through the echo.
		expect(pieceMap().get("d6")?.className).toContain("white pawn");

		await waitMs(200);
		expect(host.querySelector(".scg-piece.fading")).toBeNull();
		expect(pieceMap().has("d5")).toBe(false);
	});

	it("heumas tap en passant shares the same move path", () => {
		setup({
			fen: EP_FEN,
			inputMode: "heumas",
			turnColor: "white",
			animation: { enabled: false },
			movable: { color: "white", dests: EP_DESTS },
			heumas: {
				suggest: createMockSuggester(() => EP_DESTS),
				holdThresholdMs: 10,
			},
			events: { move: onMove, promotion: onPromotion },
		});
		pointer("pointerdown", squareEl("e5"));
		release();
		expect(onMove).toHaveBeenCalledWith("e5", "d6", {
			premove: false,
			predrop: false,
			captured: undefined,
		});
		expect(pieceMap().has("d5")).toBe(true);
	});
});

describe("fen interop regressions (chessground parity)", () => {
	it("reads the start shorthand, ~ markers and holdings delimiters", () => {
		const start = read("start");
		expect(Object.keys(start)).toHaveLength(32);
		expect(read("Q~7/8/8/8/8/8/8/8")).toEqual({
			a8: { role: "queen", color: "white" },
		});
		expect(read("8/8/8/8/8/8/8/8[pP]")).toEqual({});
	});
});
