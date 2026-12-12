import { createEffect, createMemo, For, Show } from "solid-js";
import { useDispatch } from "../../actions";
import type { GameTreeNode, MoveEntry } from "../../commands";
import {
	nagLabel,
	nagQuality,
	nagSymbolStr,
	primaryNagQuality,
} from "../../lib/nagRegistry";
import { pathsMatch, plyToMoveNumber } from "../../lib/ply";
import { formatSan, sanWithSuffix } from "../../lib/sanFormat";
import { useGameStore } from "../../stores/gameStore";
import { useGameViewerConfig } from "../../stores/gameViewerConfigStore";
import { DrawingIcon } from "../icons";
import "./MoveList.css";

interface MoveListProps {
	onDoubleClick: (entry: MoveEntry) => void;
	onContextMenu: (e: MouseEvent, entry: MoveEntry) => void;
	onDrawingContextMenu: (e: MouseEvent, entry: MoveEntry) => void;
}

function flattenTree(
	node: GameTreeNode,
	basePath: number[],
	depth: number,
	startPly: number,
	inVariation: boolean,
): MoveEntry[] {
	const entries: MoveEntry[] = [];

	if (node.children.length === 0) return entries;

	// Process mainline child (children[0]) — emit one entry
	const mainlineChild = node.children[0];
	const mainlinePath = [...basePath, 0];

	entries.push({
		path: mainlinePath,
		ply: startPly,
		san: mainlineChild.san,
		uci: mainlineChild.uci,
		is_check: mainlineChild.is_check,
		is_checkmate: mainlineChild.is_checkmate,
		nags: mainlineChild.nags,
		comment: mainlineChild.comment,
		has_drawings: hasDrawingAnnotations(mainlineChild),
		is_variation: inVariation,
		variation_depth: depth,
		move_number: plyToMoveNumber(startPly),
		is_white: startPly % 2 !== 0,
		is_branch_start: false,
	});

	// Process variation children (children[1..]) — emit entry + descendants
	for (let i = 1; i < node.children.length; i++) {
		const varChild = node.children[i];
		const varPath = [...basePath, i];

		entries.push({
			path: varPath,
			ply: startPly,
			san: varChild.san,
			uci: varChild.uci,
			is_check: varChild.is_check,
			is_checkmate: varChild.is_checkmate,
			nags: varChild.nags,
			comment: varChild.comment,
			has_drawings: hasDrawingAnnotations(varChild),
			is_variation: true,
			variation_depth: depth + 1,
			move_number: plyToMoveNumber(startPly),
			is_white: startPly % 2 !== 0,
			is_branch_start: true,
		});

		entries.push(
			...flattenTree(varChild, varPath, depth + 1, startPly + 1, true),
		);
	}

	// Recursively process mainline child's children
	entries.push(
		...flattenTree(
			mainlineChild,
			mainlinePath,
			depth,
			startPly + 1,
			inVariation,
		),
	);

	return entries;
}

function mainlineEndPath(root: GameTreeNode): number[] {
	const path: number[] = [];
	let node = root;
	while (node.children.length > 0) {
		path.push(0);
		node = node.children[0];
	}
	return path;
}

function hasDrawingAnnotations(node: GameTreeNode): boolean {
	return node.tags.some(
		(tag) => (tag.key === "%csl" || tag.key === "%cal") && tag.value.trim(),
	);
}

/** DOM id of a move entry; the list's aria-activedescendant points at it. */
function moveEntryId(path: number[]): string {
	return `move-entry-${path.join("-")}`;
}

/** Screen-reader name of a move: number, SAN, annotations, and whether it
 * sits in a variation or carries a comment or drawings. */
function moveAccessibleLabel(entry: MoveEntry, san: string): string {
	const parts = [
		`${entry.move_number}${entry.is_white ? "." : "..."} ${san}`,
		...entry.nags.map(nagLabel),
	];
	if (entry.is_variation) parts.push("variation");
	if (entry.has_drawings) parts.push("has drawings");
	if (entry.comment) parts.push(`comment: ${entry.comment}`);
	return parts.join(", ");
}

export function MoveList(props: MoveListProps) {
	const dispatch = useDispatch();
	const store = useGameStore();
	const gvConfig = useGameViewerConfig();
	const moveEntries = createMemo(() =>
		flattenTree(store.gameData()!.tree, [], 0, 1, false),
	);
	const entryElements: HTMLElement[] = [];

	const isCurrentMove = (entry: MoveEntry): boolean => {
		return pathsMatch(entry.path, store.currentPath());
	};

	createEffect(() => {
		const path = store.currentPath();
		if (path.length === 0) return;
		const index = moveEntries().findIndex((entry) =>
			pathsMatch(entry.path, path),
		);
		entryElements[index]?.scrollIntoView({
			behavior: "smooth",
			block: "nearest",
		});
	});

	const activeDescendant = () => {
		const path = store.currentPath();
		return path.length > 0 ? moveEntryId(path) : undefined;
	};

	return (
		<div
			class="move-list"
			role="listbox"
			aria-label="Moves"
			aria-activedescendant={activeDescendant()}
			tabIndex={0}
		>
			<For each={moveEntries()}>
				{(entry, index) => {
					const showMoveNumber =
						entry.is_white ||
						entry.is_branch_start ||
						index() === 0 ||
						(index() > 0 &&
							moveEntries()[index() - 1].is_variation !== entry.is_variation) ||
						(index() > 0 &&
							moveEntries()[index() - 1].variation_depth !==
								entry.variation_depth);

					const breakBefore = (() => {
						if (index() === 0) return false;
						const prev = moveEntries()[index() - 1];
						return (
							entry.is_branch_start ||
							prev.variation_depth !== entry.variation_depth ||
							(prev.is_variation && !entry.is_variation)
						);
					})();

					const san = formatSan(
						sanWithSuffix(entry.san, entry.is_check, entry.is_checkmate),
						gvConfig.notationStyle(),
					);

					const sanQuality =
						entry.nags.length > 0
							? (primaryNagQuality(entry.nags) ?? "other")
							: undefined;

					return (
						<>
							{breakBefore && <br />}
							{/* biome-ignore lint/a11y/useFocusableInteractive: focus stays on the listbox (aria-activedescendant); entries re-render on every edit and would drop focus */}
							<span
								id={moveEntryId(entry.path)}
								role="option"
								aria-selected={isCurrentMove(entry)}
								aria-label={moveAccessibleLabel(entry, san)}
								class="move-entry"
								classList={{
									"move-entry--variation": entry.is_variation,
									"move-entry--indented":
										breakBefore && entry.variation_depth > 0,
									[`move-entry--depth-${Math.min(entry.variation_depth, 3)}`]:
										entry.is_variation,
								}}
								data-ply={entry.ply}
								ref={(el) => {
									entryElements[index()] = el;
								}}
								onClick={() =>
									dispatch("move.jump-to-ply", { path: entry.path })
								}
								onDblClick={() => props.onDoubleClick(entry)}
								onContextMenu={(e) => props.onContextMenu(e, entry)}
							>
								<Show when={showMoveNumber}>
									<span
										class="move-entry__number"
										classList={{
											"move-entry__number--current": isCurrentMove(entry),
										}}
									>
										{entry.is_white
											? `${entry.move_number}.`
											: `${entry.move_number}...`}
									</span>
								</Show>
								<span
									class="move-entry__san"
									classList={{
										[`move-entry__san--${sanQuality}`]:
											sanQuality !== undefined,
										"move-entry__san--current": isCurrentMove(entry),
									}}
								>
									{san}
								</span>
								<Show when={entry.nags.length > 0}>
									<span
										class="move-entry__nags"
										classList={{
											"move-entry__nags--current": isCurrentMove(entry),
										}}
									>
										{entry.nags.map((n) => (
											<span
												class={`move-entry__nag move-entry__nag--${nagQuality(n)}`}
											>
												{nagSymbolStr(n)}
											</span>
										))}
									</span>
								</Show>
								<Show when={entry.has_drawings}>
									<span
										aria-hidden="true"
										class="move-entry__drawings"
										classList={{
											"move-entry__drawings--current": isCurrentMove(entry),
										}}
										title="Drawings on this position"
										onContextMenu={(e) => {
											e.preventDefault();
											e.stopPropagation();
											props.onDrawingContextMenu(e, entry);
										}}
									>
										<DrawingIcon size={12} />
									</span>
								</Show>
								<Show when={entry.comment}>
									<span class="move-entry__comment">{` ${entry.comment}`}</span>
								</Show>
							</span>{" "}
						</>
					);
				}}
			</For>
			{/* biome-ignore lint/a11y/useFocusableInteractive: option of the listbox above; focus stays on the listbox */}
			<span
				role="option"
				aria-selected={false}
				aria-label={`Result ${store.gameData()!.tags.result}, go to end of main line`}
				title="Go to the end of the main line"
				class="move-entry move-entry__result"
				// The result belongs to the main line, so it jumps to the main
				// line's end even while a variation is being viewed.
				onClick={() =>
					dispatch("move.jump-to-ply", {
						path: mainlineEndPath(store.gameData()!.tree),
					})
				}
			>
				{store.gameData()!.tags.result}
			</span>
		</div>
	);
}
