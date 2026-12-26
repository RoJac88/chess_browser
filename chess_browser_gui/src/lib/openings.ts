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
