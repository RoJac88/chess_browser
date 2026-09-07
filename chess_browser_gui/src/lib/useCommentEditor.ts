import { createSignal } from "solid-js";
import type { CommentTag } from "../commands";
import {
	CLOCK_COMPONENTS,
	clockParts,
	formatClockParts,
	hasClockTag,
} from "./commentTags";

export type ClockTagKind = "clk" | "clkc";

export function createCommentEditor(
	initialComment: string,
	initialTags: CommentTag[],
	clockTag: ClockTagKind,
) {
	const [text, setText] = createSignal(initialComment);
	const [tags, setTags] = createSignal(initialTags.map((tag) => ({ ...tag })));
	const [clockDrafts, setClockDrafts] = createSignal<Record<number, string[]>>(
		Object.fromEntries(
			initialTags
				.map((tag, index) => [tag, index] as const)
				.filter(([tag]) => tag.key === "%clk" || tag.key === "%clkc")
				.map(([tag, index]) => [index, clockParts(tag.value)]),
		),
	);
	const [rawMode, setRawMode] = createSignal(false);

	function updateTag(index: number, value: string) {
		setTags((current) =>
			current.map((tag, i) => (i === index ? { ...tag, value } : tag)),
		);
	}

	function addClock() {
		if (hasClockTag(tags())) return;
		setTags((current) => [
			...current,
			{ key: `%${clockTag}`, value: "0:00:00" },
		]);
	}

	function removeTag(index: number) {
		setTags((current) => current.filter((_, i) => i !== index));
		setClockDrafts((current) => {
			const next: Record<number, string[]> = {};
			for (const [key, value] of Object.entries(current)) {
				const oldIndex = Number(key);
				if (oldIndex < index) next[oldIndex] = value;
				if (oldIndex > index) next[oldIndex - 1] = value;
			}
			return next;
		});
	}

	function updateClock(index: number, component: number, value: string) {
		setClockDrafts((current) => {
			const parts = [...(current[index] ?? clockParts(tags()[index].value))];
			parts[component] = value;
			return { ...current, [index]: parts };
		});
	}

	function clockDraft(index: number, value: string) {
		return clockDrafts()[index] ?? clockParts(value);
	}

	function currentTags() {
		return tags().map((tag, index) => {
			if (tag.key !== "%clk" && tag.key !== "%clkc") return tag;
			return { ...tag, value: clockDraft(index, tag.value).join(":") };
		});
	}

	function orderedTags(): CommentTag[] {
		return currentTags()
			.map((tag, index) =>
				tag.key === "%clk" || tag.key === "%clkc"
					? { ...tag, value: formatClockParts(clockDraft(index, tag.value)) }
					: tag,
			)
			.sort((a, b) => a.key.localeCompare(b.key));
	}

	return {
		text,
		setText,
		tags,
		setTags,
		rawMode,
		setRawMode,
		clockDrafts,
		updateTag,
		addClock,
		removeTag,
		updateClock,
		clockDraft,
		currentTags,
		orderedTags,
		// re-export for template loops
		CLOCK_COMPONENTS,
	};
}
