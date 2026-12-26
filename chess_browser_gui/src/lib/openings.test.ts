import { describe, expect, it } from "vitest";
import type { GameTreeNode, OpeningName } from "../commands";
import {
	ecoBound,
	ecoInput,
	GAME_OPENING_MAX_PLIES,
	mainlineOpening,
	openingAlongPath,
} from "./openings";

function opening(eco: string, name: string): OpeningName {
	return { eco, name };
}

function node(
	san: string,
	named: OpeningName | null,
	children: GameTreeNode[] = [],
): GameTreeNode {
	return {
		fen: san,
		turn_color: "white",
		is_check: false,
		is_checkmate: false,
		legal_moves: {},
		san,
		uci: "",
		nags: [],
		comment: null,
		tags: [],
		children,
		opening: named,
	};
}

const KINGS_PAWN = opening("B00", "King's Pawn Game");
const SICILIAN = opening("B20", "Sicilian Defense");
const QUEENS_PAWN = opening("A40", "Queen's Pawn Game");

// 1. e4 c5 2. Qh5 (unnamed) a6 (unnamed), with the variation 1. d4.
function sicilianGame(): GameTreeNode {
	return node("", null, [
		node("e4", KINGS_PAWN, [
			node("c5", SICILIAN, [node("Qh5", null, [node("a6", null)])]),
		]),
		node("d4", QUEENS_PAWN),
	]);
}

describe("openingAlongPath", () => {
	it("takes the last named position on the path", () => {
		const tree = sicilianGame();
		expect(openingAlongPath(tree, [])).toBeNull();
		expect(openingAlongPath(tree, [0])).toEqual(KINGS_PAWN);
		expect(openingAlongPath(tree, [0, 0])).toEqual(SICILIAN);
		expect(openingAlongPath(tree, [0, 0, 0, 0])).toEqual(SICILIAN);
	});

	it("follows variations", () => {
		expect(openingAlongPath(sicilianGame(), [1])).toEqual(QUEENS_PAWN);
	});

	it("names a root that starts in a named position", () => {
		const tree = node("", SICILIAN, [node("Nf3", null)]);
		expect(openingAlongPath(tree, [0])).toEqual(SICILIAN);
	});

	it("stops at the end of a stale path", () => {
		expect(openingAlongPath(sicilianGame(), [0, 5, 0])).toEqual(KINGS_PAWN);
	});
});

describe("mainlineOpening", () => {
	it("follows the main line only", () => {
		expect(mainlineOpening(sicilianGame())).toEqual(SICILIAN);
		expect(mainlineOpening(node("", null))).toBeNull();
	});

	it("ignores names past the search depth", () => {
		const late = opening("C00", "French Defense");
		const build = (plies: number): GameTreeNode => {
			let tail = node("last", late);
			for (let i = 1; i < plies; i++) tail = node("filler", null, [tail]);
			return node("", null, [tail]);
		};
		expect(mainlineOpening(build(GAME_OPENING_MAX_PLIES))).toEqual(late);
		expect(mainlineOpening(build(GAME_OPENING_MAX_PLIES + 1))).toBeNull();
	});
});

describe("ecoInput", () => {
	it("keeps a code prefix, upper-cased", () => {
		expect(ecoInput("b90")).toBe("B90");
		expect(ecoInput("b")).toBe("B");
		expect(ecoInput("B9")).toBe("B9");
	});

	it("drops what cannot be part of a code", () => {
		expect(ecoInput("B901")).toBe("B90");
		expect(ecoInput("B9x")).toBe("B9");
		expect(ecoInput("F00")).toBe("");
		expect(ecoInput("90")).toBe("");
		expect(ecoInput("")).toBe("");
	});
});

describe("ecoBound", () => {
	it("widens a partial code to its range", () => {
		expect(ecoBound("B", "from")).toBe("B00");
		expect(ecoBound("B", "to")).toBe("B99");
		expect(ecoBound("b9", "from")).toBe("B90");
		expect(ecoBound("B9", "to")).toBe("B99");
	});

	it("keeps a full code", () => {
		expect(ecoBound("C60", "from")).toBe("C60");
		expect(ecoBound(" c60 ", "to")).toBe("C60");
	});

	it("is undefined without a code", () => {
		expect(ecoBound("", "from")).toBeUndefined();
		expect(ecoBound("  ", "to")).toBeUndefined();
		expect(ecoBound("Z", "to")).toBeUndefined();
	});
});
