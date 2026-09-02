import { describe, expect, it } from "vitest";
import { MAX_NAG_BADGES, nagBadgeShapes } from "./nagBadges";

function move(overrides: { san?: string; uci?: string; nags?: number[] }): {
	san: string;
	uci: string;
	nags: number[];
} {
	return {
		san: overrides.san ?? "e4",
		uci: overrides.uci ?? "e2e4",
		nags: overrides.nags ?? [1],
	};
}

describe("nagBadgeShapes", () => {
	it("anchors a single badge on the move's destination square", () => {
		const shapes = nagBadgeShapes(move({ nags: [1] }));
		expect(shapes).toHaveLength(1);
		expect(shapes[0]).toMatchObject({ orig: "e4" });
		expect(shapes[0].brush).toBeUndefined();
		expect(shapes[0].customSvg).toContain('cx="50"');
	});

	it("returns no shapes at the initial position, without NAGs, or for invalid uci", () => {
		expect(nagBadgeShapes(null)).toEqual([]);
		expect(nagBadgeShapes(undefined)).toEqual([]);
		expect(nagBadgeShapes(move({ uci: "", nags: [1] }))).toEqual([]);
		expect(nagBadgeShapes(move({ nags: [] }))).toEqual([]);
		// Null move and truncated uci carry no badge.
		expect(nagBadgeShapes(move({ san: "--", uci: "0000", nags: [1] }))).toEqual(
			[],
		);
		expect(nagBadgeShapes(move({ uci: "e2", nags: [1] }))).toEqual([]);
	});

	it.each([
		["O-O", "e1g1", "g1"],
		["O-O+", "e1g1", "g1"],
		["O-O-O", "e1c1", "c1"],
		["O-O#", "e8g8", "g8"],
		["O-O-O", "e8c8", "c8"],
	])(
		"anchors castling san %s (uci %s) at the king's landing square",
		(san, uci, expected) => {
			const shapes = nagBadgeShapes(move({ san, uci, nags: [4] }));
			expect(shapes[0]?.orig).toBe(expected);
		},
	);

	it("anchors Chess960-style castling uci (rook destination) at the conventional king square", () => {
		// King on e1, rook on f1: UCI to-square is the rook's square.
		const shapes = nagBadgeShapes(move({ san: "O-O", uci: "e1f1", nags: [4] }));
		expect(shapes[0]?.orig).toBe("g1");
		const queenside = nagBadgeShapes(
			move({ san: "O-O-O", uci: "e1b1", nags: [4] }),
		);
		expect(queenside[0]?.orig).toBe("c1");
	});

	it("keeps the promotion destination square", () => {
		const shapes = nagBadgeShapes(
			move({ san: "e8=Q", uci: "e7e8q", nags: [3] }),
		);
		expect(shapes[0]?.orig).toBe("e8");
	});

	it("stacks badges right-to-left with the first NAG on top (last painted)", () => {
		const shapes = nagBadgeShapes(move({ nags: [1, 10] }));
		expect(shapes).toHaveLength(2);
		// The first NAG is reversed to the end of the paint order...
		expect(shapes[1]?.customSvg).toContain("matrix(.4 0 0 .4 71 -12)");
		// ...and the second NAG steps one slot left.
		expect(shapes[0]?.customSvg).toContain("matrix(.4 0 0 .4 43 -12)");
	});

	it("renders at most four badges", () => {
		const shapes = nagBadgeShapes(move({ nags: [1, 10, 13, 14, 16] }));
		expect(shapes).toHaveLength(MAX_NAG_BADGES);
	});

	it("skips NAGs outside the edit-annotations dialog set without leaving gaps", () => {
		// 22 (zugzwang) and 136 (time trouble) have no dialog option.
		const shapes = nagBadgeShapes(move({ nags: [22, 136, 1] }));
		expect(shapes).toHaveLength(1);
		expect(shapes[0]?.customSvg).toContain("matrix(.4 0 0 .4 71 -12)");
	});

	it("colors quality NAGs from the theme variables with lila fallbacks", () => {
		const good = nagBadgeShapes(move({ nags: [1] }))[0]?.customSvg ?? "";
		expect(good).toContain("fill:var(--color-nag-good, #22ac38)");
		const blunder = nagBadgeShapes(move({ nags: [4] }))[0]?.customSvg ?? "";
		expect(blunder).toContain("fill:var(--color-nag-blunder, #df5353)");
	});

	it("colors non-quality NAGs with lila's per-glyph defaults", () => {
		const equal = nagBadgeShapes(move({ nags: [10] }))[0]?.customSvg ?? "";
		expect(equal).toContain("fill:#82c2ef");
		const whiteWinning =
			nagBadgeShapes(move({ nags: [18] }))[0]?.customSvg ?? "";
		expect(whiteWinning).toContain("fill:#bbbbbb");
	});
});
