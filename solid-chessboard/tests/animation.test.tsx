import { createStore } from "solid-js/store";
import { render } from "solid-js/web";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { Board } from "../src/Board";
import type { BoardConfig, Dests } from "../src/types";

const tick = () => new Promise<void>((resolve) => setTimeout(resolve, 0));
const waitMs = (ms: number) =>
	new Promise<void>((resolve) => setTimeout(resolve, ms));

let animateSpy: ReturnType<typeof vi.fn>;
let host: HTMLElement;
let setConfig: (patch: Partial<BoardConfig>) => void;

function boot(config: BoardConfig): void {
	const [store, setStore] = createStore<BoardConfig>(config);
	host = document.createElement("div");
	document.body.appendChild(host);
	render(() => <Board config={store} />, host);
	setConfig = setStore;
}

function pieceMap(target: HTMLElement): Map<string, HTMLElement> {
	const map = new Map<string, HTMLElement>();
	for (const el of target.querySelectorAll<HTMLElement>(".scg-piece")) {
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

/** Full press-release cycle on a square (click-click move flow). */
function click(sq: string): void {
	host.querySelector(`.scg-square[data-square="${sq}"]`)!.dispatchEvent(
		new MouseEvent("pointerdown", {
			bubbles: true,
			cancelable: true,
			button: 0,
		}),
	);
	window.dispatchEvent(new MouseEvent("pointerup", { bubbles: true }));
}

describe("animation", () => {
	beforeEach(() => {
		// jsdom has no Web Animations API — stub it for assertions.
		animateSpy = vi.fn(() => ({ cancel: () => {} }));
		(Element.prototype as unknown as { animate: unknown }).animate = animateSpy;
	});

	afterEach(() => {
		delete (Element.prototype as unknown as { animate?: unknown }).animate;
		host?.remove();
	});

	it("animates a programmatic position change on the reused node", async () => {
		boot({
			fen: "8/8/8/8/8/4p3/8/8",
			animation: { enabled: true, duration: 200 },
		});
		const before = host.querySelector('.scg-piece[data-square="e3"]')!;
		setConfig({ fen: "8/8/8/8/4p3/8/8/8" });
		await tick();

		expect(host.querySelector('.scg-piece[data-square="e3"]')).toBeNull();
		const after = host.querySelector('.scg-piece[data-square="e4"]')!;
		expect(after).toBe(before); // same DOM node, FLIP-style

		expect(animateSpy).toHaveBeenCalledTimes(1);
		const [keyframes, options] = animateSpy.mock.calls[0] as [
			Array<{ transform: string }>,
			{ duration: number },
		];
		expect(keyframes.map((k) => k.transform)).toEqual([
			"translate(400%, 500%)",
			"translate(400%, 400%)",
		]);
		expect(options.duration).toBe(200);
	});

	it("keeps captured pieces as half-opacity ghosts until the animation ends", async () => {
		boot({
			fen: "4r3/4R3/8/8/8/8/8/8",
			animation: { enabled: true, duration: 70 },
		});
		setConfig({ fen: "4R3/8/8/8/8/8/8/8" });
		await tick();

		// Only the capturing rook animates; the captured piece is a CSS ghost.
		expect(animateSpy).toHaveBeenCalledTimes(1);
		const [keyframes] = animateSpy.mock.calls[0] as [
			Array<Record<string, string>>,
		];
		expect(keyframes.every((k) => !("opacity" in k))).toBe(true);
		const ghost = host.querySelector('.scg-piece.fading[data-square="e8"]')!;
		expect(ghost.className).toContain("black");
		expect(ghost.className).toContain("rook");

		await waitMs(200); // removal timer is duration + 20ms
		expect(host.querySelector(".scg-piece.fading")).toBeNull();
		expect(host.querySelectorAll(".scg-piece")).toHaveLength(1);
	});

	it("does not animate when disabled", async () => {
		boot({
			fen: "4r3/4R3/8/8/8/8/8/8",
			animation: { enabled: false, duration: 200 },
		});
		setConfig({ fen: "4R3/8/8/8/8/8/8/8" });
		await tick();
		expect(animateSpy).not.toHaveBeenCalled();
		expect(host.querySelector(".scg-piece.fading")).toBeNull();
		expect(host.querySelectorAll(".scg-piece")).toHaveLength(1);
	});

	it("does not animate below 70ms (chessground parity)", async () => {
		boot({
			fen: "8/8/8/8/8/8/4p3/8",
			animation: { enabled: true, duration: 50 },
		});
		setConfig({ fen: "8/8/8/8/8/4p3/8/8" });
		await tick();
		expect(animateSpy).not.toHaveBeenCalled();
	});

	it("keeps no orphan nodes across rapid successive updates", async () => {
		boot({
			fen: "8/8/8/8/8/8/4P3/8",
			animation: { enabled: true, duration: 70 },
		});
		const fens = [
			"8/8/8/8/8/4P3/8/8",
			"8/8/8/8/4P3/8/8/8",
			"8/8/8/4P3/8/8/8/8",
		];
		for (const fen of fens) {
			setConfig({ fen });
			await tick();
		}
		await waitMs(250);
		const pieces = pieceMap(host);
		expect(pieces.size).toBe(1);
		expect(pieces.has("e5")).toBe(true);
		expect(host.querySelectorAll(".scg-piece")).toHaveLength(1);
		expect(host.querySelectorAll(".scg-piece.fading")).toHaveLength(0);
	});

	it("animates local click-moves once, not again on the fen echo", async () => {
		const dests: Dests = new Map([["e3", ["e4"]]]);
		boot({
			fen: "8/8/8/8/8/4P3/8/8",
			animation: { enabled: true, duration: 200 },
			movable: { color: "white", dests },
		});
		click("e3");
		click("e4");
		await tick();
		expect(animateSpy).toHaveBeenCalledTimes(1);

		// Host echoes the new position — must be an identity diff, no anim.
		setConfig({ fen: "8/8/8/8/4P3/8/8/8" });
		await tick();
		expect(animateSpy).toHaveBeenCalledTimes(1);
	});

	it("ghosts locally captured pieces beneath the capturer", async () => {
		const dests: Dests = new Map([["e7", ["e8"]]]);
		boot({
			fen: "4r3/4R3/8/8/8/8/8/8",
			animation: { enabled: true, duration: 70 },
			movable: { color: "white", dests },
		});
		click("e7");
		click("e8");
		await tick();

		// Mover animates (WAAPI); the captured piece is a CSS ghost, no WAAPI.
		expect(animateSpy).toHaveBeenCalledTimes(1);
		expect(
			host.querySelectorAll('.scg-piece:not(.fading)[data-square="e8"]'),
		).toHaveLength(1);
		const ghost = host.querySelector('.scg-piece.fading[data-square="e8"]')!;
		expect(ghost.className).toContain("black");

		await waitMs(200); // removal timer is duration + 20ms
		expect(host.querySelector(".scg-piece.fading")).toBeNull();
		expect(host.querySelectorAll('.scg-piece[data-square="e8"]')).toHaveLength(
			1,
		);
	});

	it("removes drag-drop captures instantly, without a ghost", async () => {
		const elementFromPoint = vi.fn(
			(_x: number, _y: number): Element | null => null,
		);
		document.elementFromPoint = elementFromPoint;
		const dests: Dests = new Map([["e7", ["e8"]]]);
		boot({
			fen: "4r3/4R3/8/8/8/8/8/8",
			animation: { enabled: true, duration: 70 },
			movable: { color: "white", dests },
		});
		const e7 = host.querySelector('.scg-square[data-square="e7"]')!;
		const e8 = host.querySelector('.scg-square[data-square="e8"]')!;
		e7.dispatchEvent(
			new MouseEvent("pointerdown", {
				bubbles: true,
				cancelable: true,
				button: 0,
			}),
		);
		elementFromPoint.mockReturnValue(e8);
		window.dispatchEvent(
			new MouseEvent("pointermove", {
				bubbles: true,
				cancelable: true,
				clientX: 100,
				clientY: 60,
			}),
		);
		window.dispatchEvent(
			new MouseEvent("pointerup", { bubbles: true, clientX: 100, clientY: 60 }),
		);
		await tick();

		// Chessground parity: drag-drop captures vanish immediately, and the
		// drop itself never animates (the piece is already under the cursor).
		expect(host.querySelector(".scg-piece.fading")).toBeNull();
		expect(animateSpy).not.toHaveBeenCalled();
		expect(host.querySelectorAll('.scg-piece[data-square="e8"]')).toHaveLength(
			1,
		);
		expect(pieceMap(host).get("e8")?.className).toContain("white");

		await waitMs(150);
		expect(host.querySelectorAll('.scg-piece[data-square="e8"]')).toHaveLength(
			1,
		);
		delete (document as unknown as { elementFromPoint?: unknown })
			.elementFromPoint;
	});

	it("applies and animates moveUci", async () => {
		boot({
			fen: "8/8/8/8/8/8/4P3/8",
			animation: { enabled: true, duration: 200 },
		});
		setConfig({ moveUci: "e2e4" });
		await tick();
		expect(pieceMap(host).has("e4")).toBe(true);
		expect(animateSpy).toHaveBeenCalledTimes(1);
	});

	it("applies the moveUci promotion suffix", async () => {
		boot({
			fen: "8/P7/8/8/8/8/8/8",
			animation: { enabled: true, duration: 200 },
		});
		setConfig({ moveUci: "a7a8q" });
		await tick();
		const pieces = pieceMap(host);
		expect(pieces.has("a8")).toBe(true);
		expect(pieces.get("a8")?.className).toContain("queen");
		expect(animateSpy).toHaveBeenCalledTimes(1);
		const [keyframes] = animateSpy.mock.calls[0] as [
			Array<{ transform: string }>,
		];
		expect(keyframes.map((k) => k.transform)).toEqual([
			"translate(0%, 100%)",
			"translate(0%, 0%)",
		]);
	});
});
