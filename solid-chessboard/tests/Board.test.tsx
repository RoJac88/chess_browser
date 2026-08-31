import { createStore } from "solid-js/store";
import { render } from "solid-js/web";
import { afterEach, describe, expect, it } from "vitest";
import { Board } from "../src/Board";
import type { BoardConfig } from "../src/types";

const START_FEN = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
const AFTER_E4 = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq e3 0 1";

const tick = () => new Promise<void>((resolve) => setTimeout(resolve, 0));

function pieceMap(host: HTMLElement): Map<string, HTMLElement> {
	const map = new Map<string, HTMLElement>();
	for (const el of host.querySelectorAll<HTMLElement>(".scg-piece")) {
		const sq = el.dataset.square;
		if (sq) map.set(sq, el);
	}
	return map;
}

describe("<Board>", () => {
	let host: HTMLElement | undefined;

	afterEach(() => {
		host?.remove();
	});

	function setup(config: BoardConfig): (patch: Partial<BoardConfig>) => void {
		const [store, setStore] = createStore<BoardConfig>(config);
		host = document.createElement("div");
		document.body.appendChild(host);
		render(() => <Board config={store} />, host);
		return setStore;
	}

	it("renders the board shell", () => {
		setup({ fen: START_FEN });
		expect(host?.querySelector(".scg-wrap")).not.toBeNull();
		expect(host?.querySelector(".scg-board")).not.toBeNull();
	});

	it("renders 64 squares and 32 pieces from the start position", () => {
		setup({ fen: START_FEN });
		expect(host?.querySelectorAll(".scg-square")).toHaveLength(64);
		expect(host?.querySelectorAll(".scg-piece")).toHaveLength(32);
		expect(host?.querySelector('.scg-square[data-square="a1"]')).not.toBeNull();
		expect(
			host?.querySelector('.scg-piece[data-square="e1"]')?.className,
		).toContain("king");
	});

	it("moves pieces in place on fen change (no needless remounts)", async () => {
		const setConfig = setup({ fen: START_FEN });
		const before = pieceMap(host!);
		expect(before.size).toBe(32);
		const a2 = before.get("a2")!;
		const b8 = before.get("b8")!;

		setConfig({ fen: AFTER_E4 });
		await tick();

		const after = pieceMap(host!);
		expect(after.size).toBe(32);
		expect(after.get("a2")).toBe(a2); // unchanged square keeps its DOM node
		expect(after.get("b8")).toBe(b8);
		expect(after.has("e2")).toBe(false);
		expect(after.get("e4")!.style.transform).toBe("translate(400%, 400%)");
	});

	it("flips orientation without remounting squares or pieces", async () => {
		const setConfig = setup({ fen: START_FEN });
		const a1Square = host!.querySelector<HTMLElement>(
			'.scg-square[data-square="a1"]',
		)!;
		const e1King = host!.querySelector<HTMLElement>(
			'.scg-piece[data-square="e1"]',
		)!;
		expect(e1King.style.transform).toBe("translate(400%, 700%)");

		setConfig({ orientation: "black" });
		await tick();

		expect(a1Square.isConnected).toBe(true);
		expect(e1King.isConnected).toBe(true);
		expect(e1King.style.transform).toBe("translate(300%, 0%)");
		expect(
			host!.querySelector(".scg-wrap")!.getAttribute("data-orientation"),
		).toBe("black");
	});

	it("toggles coordinates", async () => {
		const setConfig = setup({ fen: START_FEN, coordinates: true });
		expect(host?.querySelector(".scg-coords.files")).not.toBeNull();
		expect(host?.querySelector(".scg-coords.ranks")).not.toBeNull();

		setConfig({ coordinates: false });
		await tick();
		expect(host?.querySelector(".scg-coords")).toBeNull();
	});

	it("labels coordinates per orientation", async () => {
		const setConfig = setup({ fen: START_FEN, coordinates: true });
		const files = host!.querySelectorAll(".scg-coords.files span");
		const ranks = host!.querySelectorAll(".scg-coords.ranks span");
		expect(files[0].textContent).toBe("a");
		expect(files[7].textContent).toBe("h");
		expect(ranks[0].textContent).toBe("8");
		expect(ranks[7].textContent).toBe("1");

		setConfig({ orientation: "black" });
		await tick();
		expect(files[0].textContent).toBe("h");
		expect(ranks[0].textContent).toBe("1");
	});

	it("highlights last move squares", () => {
		setup({ fen: AFTER_E4, lastMove: ["e2", "e4"] });
		expect(
			host?.querySelector('.scg-square.last-move[data-square="e2"]'),
		).not.toBeNull();
		expect(
			host?.querySelector('.scg-square.last-move[data-square="e4"]'),
		).not.toBeNull();
	});

	it("highlights the checked king (boolean check resolves turnColor)", () => {
		setup({
			fen: "8/8/8/8/8/8/8/4k3",
			check: true,
			turnColor: "black",
		});
		expect(
			host?.querySelector('.scg-square.check[data-square="e1"]'),
		).not.toBeNull();
	});

	it("respects the highlight toggles", () => {
		setup({
			fen: AFTER_E4,
			lastMove: ["e2", "e4"],
			highlight: { lastMove: false, check: true },
		});
		expect(host?.querySelector(".scg-square.last-move")).toBeNull();
	});

	it("falls back to a checkerboard when no board image is set", () => {
		setup({ fen: START_FEN });
		const board = host!.querySelector(".scg-board") as HTMLElement;
		expect(board.style.getPropertyValue("--scg-board-dark")).toBe("");
		expect(board.style.getPropertyValue("--scg-board-bg")).toBe("");
	});

	it("exposes asset urls as css custom properties", () => {
		setup({
			fen: START_FEN,
			assets: { pieceSet: "merida", boardBackground: "/boards/wood.jpg" },
		});
		const board = host!.querySelector(".scg-board") as HTMLElement;
		expect(board.style.getPropertyValue("--scg-piece-wp")).toBe(
			'url("/piece/merida/wP.svg")',
		);
		expect(board.style.getPropertyValue("--scg-board-bg")).toBe(
			'url("/boards/wood.jpg")',
		);
		expect(board.style.getPropertyValue("--scg-board-dark")).toBe(
			"transparent",
		);
	});
});
