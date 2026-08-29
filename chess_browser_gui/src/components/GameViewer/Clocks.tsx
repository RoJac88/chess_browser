import { createMemo, Show } from "solid-js";
import { isClockTag } from "../../lib/commentTags";
import {
	parseClockValueToSeconds,
	resolveTimeControlStart,
} from "../../lib/timeControl";
import { useGameStore } from "../../stores/gameStore";
import { useGameViewerConfig } from "../../stores/gameViewerConfigStore";
import type { CommentTag, GameTreeNode } from "../../types";
import "./Clocks.css";

interface ClocksProps {
	onContextMenu: (event: MouseEvent) => void;
}

type ClockColor = "white" | "black";

function clockValue(node: GameTreeNode): string | null {
	// Prefer the cumulative clock when both annotations are present.
	return (
		node.tags.find((tag) => tag.key === "%clkc")?.value ??
		node.tags.find((tag) => tag.key === "%clk")?.value ??
		null
	);
}

function hasClockAnnotationsInTree(node: GameTreeNode): boolean {
	return (
		clockValue(node) !== null || node.children.some(hasClockAnnotationsInTree)
	);
}

function initialClockValue(tags: CommentTag[]): string | null {
	return (
		tags.find((tag) => tag.key === "%clkc")?.value ??
		tags.find((tag) => tag.key === "%clk")?.value ??
		null
	);
}

function hasInitialClock(tags: CommentTag[]): boolean {
	return tags.some((tag) => isClockTag(tag.key));
}

function mainlineMove1ObservedMax(tree: GameTreeNode): number | null {
	const whiteMove1 = tree.children[0];
	const blackMove1 = whiteMove1?.children[0];

	const observed: number[] = [];
	for (const node of [whiteMove1, blackMove1]) {
		if (!node) continue;
		const value = clockValue(node);
		if (value === null) continue;
		const seconds = parseClockValueToSeconds(value);
		if (seconds !== null) observed.push(seconds);
	}
	return observed.length > 0 ? Math.max(...observed) : null;
}

function clocksAtPath(
	tree: GameTreeNode,
	initialTags: CommentTag[],
	timeControlStart: string | null,
	path: number[],
): Record<ClockColor, string | null> {
	// Both players start with the same known initial time (an explicit
	// %clk/%clkc in the initial tags, else the resolved TimeControl fallback).
	// A color with no move annotation inherits this seed — or its last known
	// value — so we replicate the previously known clock state.
	const start = initialClockValue(initialTags) ?? timeControlStart;
	const clocks: Record<ClockColor, string | null> = {
		white: start,
		black: start,
	};

	let node = tree;

	for (const childIndex of path) {
		const child = node.children[childIndex];
		if (!child) break;

		// The child position's turn_color is the side to move after the move,
		// so the annotation on that child belongs to the player who just moved.
		const mover: ClockColor = child.turn_color === "white" ? "black" : "white";
		const value = clockValue(child);
		if (value !== null) clocks[mover] = value;
		node = child;
	}

	return clocks;
}

function formatClock(
	value: string | null,
	showSeconds: boolean,
	showFractional: boolean,
): string {
	if (value === null) return showSeconds ? "0:00:00" : "0:00";

	const match = /^(\d+):(\d{1,2})(?::(\d{1,2})(?:\.(\d+))?)?$/.exec(
		value.trim(),
	);
	if (!match) return value;

	const [, hours, minutes, seconds, fraction] = match;
	const minuteText = minutes.padStart(2, "0");
	if (!seconds || !showSeconds) return `${hours}:${minuteText}`;

	const secondText = seconds.padStart(2, "0");
	if (!fraction || !showFractional)
		return `${hours}:${minuteText}:${secondText}`;
	return `${hours}:${minuteText}:${secondText}.${fraction}`;
}

export function Clocks(props: ClocksProps) {
	const gameStore = useGameStore();
	const configStore = useGameViewerConfig();
	const data = () => gameStore.gameData();
	const customTags = () => data()!.tags.custom_tags;
	const timeControlStart = createMemo(() =>
		resolveTimeControlStart(
			customTags(),
			mainlineMove1ObservedMax(data()!.tree),
		),
	);
	const clocks = createMemo(() =>
		clocksAtPath(
			data()!.tree,
			data()!.initial_tags,
			timeControlStart(),
			gameStore.currentPath(),
		),
	);
	const hasClocks = createMemo(
		() =>
			hasInitialClock(data()!.initial_tags) ||
			timeControlStart() !== null ||
			hasClockAnnotationsInTree(data()!.tree),
	);

	return (
		<Show when={hasClocks()}>
			<div
				class="game-viewer__clocks"
				classList={{
					"game-viewer__clocks--hidden": configStore.clocksHidden(),
				}}
				onContextMenu={props.onContextMenu}
			>
				<div
					role="timer"
					class="clocks__cell clocks__cell--white"
					aria-label="White clock"
				>
					<span
						class="clocks__indicator clocks__indicator--white"
						aria-hidden="true"
					/>
					<span class="clocks__time">
						{formatClock(
							clocks().white,
							configStore.clocksShowSeconds(),
							configStore.clocksShowFractional(),
						)}
					</span>
				</div>
				<div
					role="timer"
					class="clocks__cell clocks__cell--black"
					aria-label="Black clock"
				>
					<span
						class="clocks__indicator clocks__indicator--black"
						aria-hidden="true"
					/>
					<span class="clocks__time">
						{formatClock(
							clocks().black,
							configStore.clocksShowSeconds(),
							configStore.clocksShowFractional(),
						)}
					</span>
				</div>
			</div>
		</Show>
	);
}
