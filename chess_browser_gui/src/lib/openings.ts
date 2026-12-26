import type { GameTreeNode, OpeningName } from "../commands";

/**
 * How many half-moves of the main line name the game's own opening. Mirrors
 * `openings::MAX_PLIES` in chess_browser_core, which classifies stored games
 * the same way.
 */
export const GAME_OPENING_MAX_PLIES = 40;

/**
 * The opening of the position at `path`: the last named position on the way
 * from the root to it, or `null` before the first one.
 */
export function openingAlongPath(
	tree: GameTreeNode,
	path: number[],
): OpeningName | null {
	let opening = tree.opening;
	let node: GameTreeNode = tree;
	for (const index of path) {
		const child = node.children[index];
		if (!child) break;
		node = child;
		opening = node.opening ?? opening;
	}
	return opening;
}

/**
 * The game's own opening: the last named position in the first
 * {@link GAME_OPENING_MAX_PLIES} half-moves of its main line.
 */
export function mainlineOpening(tree: GameTreeNode): OpeningName | null {
	let opening = tree.opening;
	let node = tree.children[0];
	for (let ply = 1; node && ply <= GAME_OPENING_MAX_PLIES; ply++) {
		opening = node.opening ?? opening;
		node = node.children[0];
	}
	return opening;
}

/**
 * Keeps what can start an ECO code (`A00` to `E99`) as it is typed: a
 * volume letter, then up to two digits, upper-cased. Anything else is
 * dropped, so the field never holds a value the filter would ignore.
 */
export function ecoInput(value: string): string {
	return value.toUpperCase().match(/^[A-E]\d{0,2}/)?.[0] ?? "";
}

/**
 * The ECO code a filter bound stands for: a partial code widens to its
 * whole range, so `B` is `B00` as a start and `B99` as an end, and `B9` is
 * `B90` or `B99`. Returns undefined for an empty or unusable value.
 */
export function ecoBound(
	value: string,
	end: "from" | "to",
): string | undefined {
	const code = ecoInput(value.trim());
	if (code === "") return undefined;
	const fill = end === "from" ? "00" : "99";
	return code + fill.slice(code.length - 1);
}
