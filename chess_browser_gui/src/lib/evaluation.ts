import type { CommentTag, EngineLine } from "../commands";

const WRITE_EVAL_POLICY_VALUES: WriteEvalPolicy[] = [
	"overwrite",
	"write_missing",
	"never",
];

export function isWriteEvalPolicy(
	value: string | null,
): value is WriteEvalPolicy {
	return (
		value != null && WRITE_EVAL_POLICY_VALUES.includes(value as WriteEvalPolicy)
	);
}

export interface ParsedEvalTag {
	score: string;
	depth: number | null;
}

export function parseEvalTag(value: string): ParsedEvalTag {
	const separator = value.indexOf(",");
	if (separator < 0) {
		return { score: value.trim(), depth: null };
	}

	const score = value.slice(0, separator).trim();
	const rawDepth = value.slice(separator + 1).trim();
	const depth = /^[1-9]\d*$/.test(rawDepth) ? Number(rawDepth) : null;
	return {
		score,
		depth: Number.isSafeInteger(depth) ? depth : null,
	};
}

export function effectiveEvalDepth(
	value: string,
	fallbackDepth: number,
): number {
	return parseEvalTag(value).depth ?? fallbackDepth;
}

export function formatEvalTag(line: EngineLine, depth: number): string | null {
	const score =
		line.scoreMate != null
			? `#${line.scoreMate}`
			: line.scoreCp != null
				? (line.scoreCp / 100).toFixed(2)
				: null;
	if (score == null) return null;
	return `${score},${depth}`;
}

export function applyEvalPolicy(
	tags: CommentTag[],
	value: string,
	depth: number,
	fallbackDepth: number,
	policy: WriteEvalPolicy,
): { tags: CommentTag[]; changed: boolean } {
	if (policy === "never") return { tags, changed: false };

	const evalIndexes = tags.flatMap((tag, index) =>
		tag.key === "%eval" ? [index] : [],
	);
	if (evalIndexes.length === 0) {
		return {
			tags: [...tags, { key: "%eval", value }],
			changed: true,
		};
	}

	if (policy === "write_missing") return { tags, changed: false };

	const currentDepth = Math.max(
		1,
		...evalIndexes.map((index) =>
			effectiveEvalDepth(tags[index].value, fallbackDepth),
		),
	);
	if (currentDepth > depth) return { tags, changed: false };

	const firstEvalIndex = evalIndexes[0];
	const next: CommentTag[] = [];
	let replaced = false;
	for (let index = 0; index < tags.length; index++) {
		const tag = tags[index];
		if (tag.key !== "%eval") {
			next.push(tag);
			continue;
		}
		if (!replaced) {
			next.push({ key: "%eval", value });
			replaced = true;
		}
	}

	const changed =
		evalIndexes.length > 1 || tags[firstEvalIndex].value !== value;
	return { tags: changed ? next : tags, changed };
}
export const WRITE_EVAL_POLICIES = [
	{ value: "overwrite", label: "Write/Overwrite evals" },
	{ value: "write_missing", label: "Write when missing" },
	{ value: "never", label: "Never write" },
] as const;

export type WriteEvalPolicy = (typeof WRITE_EVAL_POLICIES)[number]["value"];
