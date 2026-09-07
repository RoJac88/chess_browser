/** Serialises the in-memory `GameTreeNode` into the backend `AnnotatedGameDto` shape. */
import type { AnnotatedGameDto, GameTreeNode } from "../commands";

function chainToAnnotations(
	node: GameTreeNode,
	extras: GameTreeNode[],
): AnnotatedGameDto["moves"] {
	const moves: AnnotatedGameDto["moves"] = [
		{
			san: node.san,
			uci: node.uci,
			nags: [...node.nags],
			comment: node.comment,
			tags: node.tags.map((tag) => ({ ...tag })),
			variations: extras.map((variation) => chainToAnnotations(variation, [])),
		},
	];

	const next = node.children[0];
	if (next) {
		moves.push(...chainToAnnotations(next, node.children.slice(1)));
	}
	return moves;
}

export function annotatedGameFromTree(
	initialComment: string | null,
	initialTags: AnnotatedGameDto["initial_tags"],
	tree: GameTreeNode,
): AnnotatedGameDto {
	const mainline = tree.children[0];
	return {
		initial_comment: initialComment,
		initial_tags: initialTags.map((tag) => ({ ...tag })),
		moves: mainline ? chainToAnnotations(mainline, tree.children.slice(1)) : [],
	};
}
