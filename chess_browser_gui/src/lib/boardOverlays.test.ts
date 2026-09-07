import { describe, expect, it } from "vitest";
import type { EngineInfo, EngineLine } from "../commands";
import {
	composeOverlayShapes,
	ENGINE_ARROW_OPACITY,
	engineArrowShapes,
	lastMoveArrowShape,
	MAX_ENGINE_ARROWS,
} from "./boardOverlays";

const FEN = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1";

function line(uci: string): EngineLine {
	return { pv: [], uciPv: [uci], scoreCp: 10, scoreMate: null };
}

function info(overrides: Partial<EngineInfo> = {}): EngineInfo {
	return {
		fen: FEN,
		depth: 12,
		maxDepthReached: false,
		nps: 1000,
		supportsMultiPv: true,
		lines: [line("e7e5"), line("g8f6"), line("d7d5"), line("b8c6")],
		status: "searching",
		...overrides,
	};
}

describe("lastMoveArrowShape", () => {
	it("returns null without a previous move (game start)", () => {
		expect(lastMoveArrowShape(null)).toBeNull();
	});

	it("builds the previous-move arrow with the lastMove brush", () => {
		expect(lastMoveArrowShape(["e2", "e4"])).toEqual({
			orig: "e2",
			dest: "e4",
			brush: "lastMove",
		});
	});

	it("rejects malformed squares and zero-length moves", () => {
		expect(lastMoveArrowShape(["e9", "e4"])).toBeNull();
		expect(lastMoveArrowShape(["e2", "e2"])).toBeNull();
	});
});

describe("engineArrowShapes", () => {
	it("returns nothing without engine info", () => {
		expect(engineArrowShapes(null, FEN)).toEqual([]);
	});

	it("only draws for the position the engine analyzed", () => {
		expect(
			engineArrowShapes(info(), "rnbqkbnr/8/8/8/8/8/8/8 w - - 0 1"),
		).toEqual([]);
	});

	it("draws nothing once the engine is stopped", () => {
		expect(engineArrowShapes(info({ status: "stopped" }), FEN)).toEqual([]);
	});

	it("draws paused lines (last analysis stays visible)", () => {
		expect(engineArrowShapes(info({ status: "paused" }), FEN)).toHaveLength(3);
	});

	it("caps the arrows at three and fades them by multipv rank", () => {
		const shapes = engineArrowShapes(info(), FEN);
		expect(shapes).toHaveLength(MAX_ENGINE_ARROWS);
		expect(shapes.map((s) => s.orig + s.dest)).toEqual([
			"e7e5",
			"g8f6",
			"d7d5",
		]);
		expect(shapes.map((s) => s.opacity)).toEqual([...ENGINE_ARROW_OPACITY]);
		expect(shapes.every((s) => s.brush === "engine")).toBe(true);
	});

	it("skips lines without a usable first pv move, keeping the ramp dense", () => {
		const shapes = engineArrowShapes(
			info({
				lines: [line("e7e5"), { ...line("g8f6"), uciPv: [] }, line("d7d5")],
			}),
			FEN,
		);
		expect(shapes.map((s) => s.orig + s.dest)).toEqual(["e7e5", "d7d5"]);
		expect(shapes[1]?.opacity).toBe(ENGINE_ARROW_OPACITY[1]);
	});
});

describe("composeOverlayShapes", () => {
	const base = {
		lastMove: ["e2", "e4"] as [string, string],
		lastMoveHighlight: "squares",
		engineInfo: info(),
		currentFen: FEN,
		showEngineArrows: true,
	} as const;

	it("defaults to no overlays (squares highlight + engine arrows may be off)", () => {
		expect(composeOverlayShapes({ ...base, showEngineArrows: false })).toEqual(
			[],
		);
	});

	it("draws the previous-move arrow only in arrow mode", () => {
		expect(
			composeOverlayShapes({
				...base,
				showEngineArrows: false,
				lastMoveHighlight: "arrow",
			}),
		).toEqual([{ orig: "e2", dest: "e4", brush: "lastMove" }]);
	});

	it("draws engine arrows regardless of the previous-move mode", () => {
		const shapes = composeOverlayShapes({
			...base,
			lastMoveHighlight: "arrow",
		});
		expect(shapes[0]?.brush).toBe("lastMove");
		expect(shapes.slice(1)).toHaveLength(MAX_ENGINE_ARROWS);
	});
});
