import { createMemo, Show } from "solid-js";
import { isClockTag } from "../../lib/commentTags";
import { timeControlFromTags } from "../../lib/timeControl";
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

function clocksAtPath(
	tree: GameTreeNode,
	initialTags: CommentTag[],
	customTags: [string, string][] | undefined,
	path: number[],
): Record<ClockColor, string | null> {
	const clocks: Record<ClockColor, string | null> = {
		white: null,
		black: null,
	};

	if (path.length === 0) {
		// The initial position is White to move. An explicit %clk/%clkc
		// annotation takes precedence; otherwise fall back to the PGN
		// TimeControl header to seed both players' clocks.
		const value =
			initialClockValue(initialTags) ?? timeControlFromTags(customTags);
		if (value !== null) {
			clocks.white = value;
			clocks.black = value;
		}
		return clocks;
	}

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
	const clocks = createMemo(() =>
		clocksAtPath(
			data()!.tree,
			data()!.initial_tags,
			customTags(),
			gameStore.currentPath(),
		),
	);
	const hasClocks = createMemo(
		() =>
			hasInitialClock(data()!.initial_tags) ||
			timeControlFromTags(customTags()) !== null ||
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
