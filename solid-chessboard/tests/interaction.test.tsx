import { createStore } from "solid-js/store";
import { render } from "solid-js/web";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { Board } from "../src/Board";
import type { BoardConfig, Dests } from "../src/types";

let animateSpy: ReturnType<typeof vi.fn>;

const tick = () => new Promise<void>((resolve) => setTimeout(resolve, 0));

const PAWN_E3 = "8/8/8/8/8/4P3/8/8";

function mouse(type: string, opts: MouseEventInit = {}): MouseEvent {
	return new MouseEvent(type, {
		bubbles: true,
		cancelable: true,
		button: 0,
		...opts,
	});
}

describe("<Board> interaction", () => {
	let host: HTMLElement;
	let elementFromPoint: ReturnType<typeof vi.fn<() => Element | null>>;

	beforeEach(() => {
		host = document.createElement("div");
		document.body.appendChild(host);
		elementFromPoint = vi.fn(() => null);
		document.elementFromPoint = elementFromPoint;
	});

	afterEach(() => {
		host.remove();
	});

	function setup(config: BoardConfig): void {
		const [store] = createStore<BoardConfig>(config);
		render(() => <Board config={store} />, host);
	}

	function square(sq: string): HTMLElement {
		const el = host.querySelector<HTMLElement>(
			`.scg-square[data-square="${sq}"]`,
		);
		if (!el) throw new Error(`missing square ${sq}`);
		return el;
	}

	/** A full press-release cycle, like a real mouse click. */
	function click(sq: string): void {
		square(sq).dispatchEvent(mouse("pointerdown"));
		window.dispatchEvent(mouse("pointerup"));
	}

	function pieceMap(): Map<string, HTMLElement> {
		const map = new Map<string, HTMLElement>();
		for (const el of host.querySelectorAll<HTMLElement>(".scg-piece")) {
			const sq = el.dataset.square;
			if (
				sq &&
				!el.classList.contains("ghost") &&
				!el.classList.contains("fading")
			)
				map.set(sq, el);
		}
		return map;
	}

	it("selects and moves via click-click", () => {
		const onMove = vi.fn();
		const onChange = vi.fn();
		const dests: Dests = new Map([["e3", ["e4"]]]);
		setup({
			fen: PAWN_E3,
			movable: { color: "white", dests },
			events: { move: onMove, change: onChange },
		});
		const e3 = square("e3");
		click("e3");
		expect(e3.classList.contains("selected")).toBe(true);
		expect(square("e4").classList.contains("dest")).toBe(true);

		click("e4");
		const pieces = pieceMap();
		expect(pieces.has("e3")).toBe(false);
		expect(pieces.has("e4")).toBe(true);
		expect(onMove).toHaveBeenCalledWith("e3", "e4", {
			premove: false,
			predrop: false,
			captured: undefined,
		});
		expect(onChange).toHaveBeenCalledTimes(1);
		expect(e3.classList.contains("selected")).toBe(false);
		expect(square("e4").classList.contains("dest")).toBe(false);
	});

	it("deselects on second click and ignores non-dest clicks", () => {
		const dests: Dests = new Map([["e3", ["e4"]]]);
		setup({ fen: PAWN_E3, movable: { color: "white", dests } });
		const e3 = square("e3");
		click("e3");
		click("e3");
		expect(e3.classList.contains("selected")).toBe(false);

		click("e3");
		click("a1");
		expect(e3.classList.contains("selected")).toBe(false);
		expect(pieceMap().has("e3")).toBe(true);
	});

	it("drags pieces to a legal destination", () => {
		const onMove = vi.fn();
		const dests: Dests = new Map([["e3", ["e4"]]]);
		setup({
			fen: PAWN_E3,
			movable: { color: "white", dests },
			events: { move: onMove },
		});
		const e3 = square("e3");
		const e4 = square("e4");
		e3.dispatchEvent(mouse("pointerdown"));
		elementFromPoint.mockReturnValue(e4);
		window.dispatchEvent(mouse("pointermove", { clientX: 120, clientY: 90 }));

		expect(
			host.querySelector('.scg-piece.ghost[data-square="e3"]'),
		).not.toBeNull();
		expect(
			host.querySelector('.scg-piece.dragging[data-square="e3"]'),
		).not.toBeNull();

		window.dispatchEvent(mouse("pointerup", { clientX: 120, clientY: 90 }));
		const pieces = pieceMap();
		expect(pieces.has("e4")).toBe(true);
		expect(pieces.has("e3")).toBe(false);
		expect(onMove).toHaveBeenCalledWith("e3", "e4", {
			premove: false,
			predrop: false,
			captured: undefined,
		});
		expect(host.querySelector(".scg-piece.ghost")).toBeNull();
	});

	it("reverts drops on illegal squares", () => {
		const onMove = vi.fn();
		const dests: Dests = new Map([["e3", ["e4"]]]);
		setup({
			fen: PAWN_E3,
			movable: { color: "white", dests },
			events: { move: onMove },
		});
		const e3 = square("e3");
		e3.dispatchEvent(mouse("pointerdown"));
		elementFromPoint.mockReturnValue(square("a1"));
		window.dispatchEvent(mouse("pointermove", { clientX: 10, clientY: 500 }));
		window.dispatchEvent(mouse("pointerup", { clientX: 10, clientY: 500 }));
		const pieces = pieceMap();
		expect(pieces.has("e3")).toBe(true);
		expect(pieces.has("a1")).toBe(false);
		expect(onMove).not.toHaveBeenCalled();
	});

	it("does not select or move when viewOnly", () => {
		const dests: Dests = new Map([["e3", ["e4"]]]);
		setup({
			fen: PAWN_E3,
			viewOnly: true,
			movable: { color: "white", dests },
		});
		square("e3").dispatchEvent(mouse("pointerdown"));
		window.dispatchEvent(mouse("pointerup"));
		expect(square("e3").classList.contains("selected")).toBe(false);
		expect(pieceMap().has("e3")).toBe(true);
	});

	it("deletes pieces dropped off the board with deleteOnDropOff", () => {
		const onChange = vi.fn();
		setup({
			fen: PAWN_E3,
			movable: { free: true },
			draggable: { deleteOnDropOff: true },
			events: { change: onChange },
		});
		square("e3").dispatchEvent(mouse("pointerdown"));
		window.dispatchEvent(mouse("pointermove", { clientX: -40, clientY: -40 }));
		window.dispatchEvent(mouse("pointerup", { clientX: -40, clientY: -40 }));
		expect(pieceMap().size).toBe(0);
		expect(onChange).toHaveBeenCalledTimes(1);
	});

	it("prevents the context menu only when disableContextMenu is set", () => {
		const dests: Dests = new Map([["e3", ["e4"]]]);
		setup({
			fen: PAWN_E3,
			disableContextMenu: true,
			movable: { color: "white", dests },
		});
		const prevented = mouse("contextmenu");
		const spy = vi.spyOn(prevented, "preventDefault");
		square("e3").dispatchEvent(prevented);
		expect(spy).toHaveBeenCalledTimes(1);
	});

	it("allows the context menu by default", () => {
		setup({ fen: PAWN_E3 });
		const ev = mouse("contextmenu");
		const spy = vi.spyOn(ev, "preventDefault");
		square("e3").dispatchEvent(ev);
		expect(spy).not.toHaveBeenCalled();
	});

	it("completes castling with autoCastle", () => {
		const dests: Dests = new Map([["e1", ["f1", "g1"]]]);
		setup({
			fen: "8/8/8/8/8/8/8/4K2R",
			movable: { color: "white", dests },
		});
		click("e1");
		click("g1");
		const pieces = pieceMap();
		expect(pieces.has("g1")).toBe(true);
		expect(pieces.get("f1")?.className).toContain("rook");
		expect(pieces.has("h1")).toBe(false);
		expect(pieces.has("e1")).toBe(false);
	});

	it("routes pawn-to-last-rank moves to the promotion event", () => {
		const onMove = vi.fn();
		const onPromotion = vi.fn();
		const dests: Dests = new Map([["a7", ["a8"]]]);
		setup({
			fen: "8/P7/8/8/8/8/8/8",
			movable: { color: "white", dests },
			events: { move: onMove, promotion: onPromotion },
		});
		click("a7");
		click("a8");
		expect(onPromotion).toHaveBeenCalledWith("a7", "a8");
		expect(onMove).not.toHaveBeenCalled();
		expect(pieceMap().has("a8")).toBe(true);
	});

	it("reports captured pieces in move metadata", () => {
		const onMove = vi.fn();
		const dests: Dests = new Map([["e7", ["e8"]]]);
		setup({
			fen: "4r3/4R3/8/8/8/8/8/8",
			animation: { enabled: false },
			movable: { color: "white", dests },
			events: { move: onMove },
		});
		click("e7");
		click("e8");
		expect(onMove).toHaveBeenCalledWith("e7", "e8", {
			premove: false,
			predrop: false,
			captured: { role: "rook", color: "black" },
		});
		// The captured piece's node must be gone, not stacked under the capturer.
		expect(host.querySelectorAll('.scg-piece[data-square="e8"]')).toHaveLength(
			1,
		);
		expect(pieceMap().get("e8")?.className).toContain("white");
	});

	it("removes captured pieces in free mode (no stale stacking)", () => {
		setup({
			fen: "8/2p5/8/8/8/8/3P4/8",
			animation: { enabled: false },
			movable: { free: true, color: "both" },
		});
		click("d2");
		click("d4");
		click("c7");
		click("c5");
		click("c5");
		click("d4");
		const pieces = pieceMap();
		expect(pieces.size).toBe(1);
		expect(pieces.get("d4")?.className).toContain("black");
		expect(host.querySelectorAll('.scg-piece[data-square="d4"]')).toHaveLength(
			1,
		);
	});

	it("does not select pieces of the wrong color", async () => {
		setup({
			fen: "8/8/8/8/8/8/4p3/8",
			movable: { color: "white", dests: new Map() },
		});
		square("e2").dispatchEvent(mouse("pointerdown"));
		window.dispatchEvent(mouse("pointerup"));
		expect(square("e2").classList.contains("selected")).toBe(false);
		await tick();
	});

	it("deselects on Escape", () => {
		const dests: Dests = new Map([["e3", ["e4"]]]);
		setup({ fen: PAWN_E3, movable: { color: "white", dests } });
		click("e3");
		expect(square("e3").classList.contains("selected")).toBe(true);
		window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
		expect(square("e3").classList.contains("selected")).toBe(false);
	});

	it("fires events.select on selection and deselection", () => {
		const onSelect = vi.fn();
		const dests: Dests = new Map([["e3", ["e4"]]]);
		setup({
			fen: PAWN_E3,
			movable: { color: "white", dests },
			events: { select: onSelect },
		});
		click("e3");
		expect(onSelect).toHaveBeenLastCalledWith("e3");
		click("e3");
		expect(onSelect).toHaveBeenLastCalledWith(undefined);
	});

	it("fires events.select with undefined when a move clears the selection", () => {
		const onSelect = vi.fn();
		const dests: Dests = new Map([["e3", ["e4"]]]);
		setup({
			fen: PAWN_E3,
			movable: { color: "white", dests },
			events: { select: onSelect },
		});
		click("e3");
		click("e4");
		expect(onSelect).toHaveBeenLastCalledWith(undefined);
	});

	it("highlights the legal destination under the pointer during a drag", () => {
		const dests: Dests = new Map([["e3", ["e4"]]]);
		setup({ fen: PAWN_E3, movable: { color: "white", dests } });
		square("e3").dispatchEvent(mouse("pointerdown"));
		elementFromPoint.mockReturnValue(square("e4"));
		window.dispatchEvent(mouse("pointermove", { clientX: 100, clientY: 80 }));
		expect(square("e4").classList.contains("drag-over-dest")).toBe(true);

		elementFromPoint.mockReturnValue(square("a1")); // not a legal dest
		window.dispatchEvent(mouse("pointermove", { clientX: 10, clientY: 500 }));
		expect(square("e4").classList.contains("drag-over-dest")).toBe(false);
		expect(square("a1").classList.contains("drag-over-dest")).toBe(false);
		window.dispatchEvent(mouse("pointerup", { clientX: 10, clientY: 500 }));
	});

	it("does not animate drag-drops", () => {
		animateSpy = vi.fn(() => ({ cancel: () => {} }));
		(Element.prototype as unknown as { animate: unknown }).animate = animateSpy;
		const onMove = vi.fn();
		const dests: Dests = new Map([["e3", ["e4"]]]);
		setup({
			fen: PAWN_E3,
			animation: { enabled: true, duration: 200 },
			movable: { color: "white", dests },
			events: { move: onMove },
		});
		square("e3").dispatchEvent(mouse("pointerdown"));
		elementFromPoint.mockReturnValue(square("e4"));
		window.dispatchEvent(mouse("pointermove", { clientX: 120, clientY: 90 }));
		window.dispatchEvent(mouse("pointerup", { clientX: 120, clientY: 90 }));
		expect(onMove).toHaveBeenCalledTimes(1);
		expect(animateSpy).not.toHaveBeenCalled();
	});
});
