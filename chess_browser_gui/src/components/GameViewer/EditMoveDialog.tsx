import { createSignal, For, Show } from "solid-js";
import { useAction, useDispatch } from "../../actions";
import type { CommentTag } from "../../types";
import { CodeIcon, DeleteIcon, EditIcon, LockIcon } from "../icons";
import { Button } from "../ui/Button";
import { Chip } from "../ui/Chip";
import { IconButton } from "../ui/IconButton";
import { Modal } from "../ui/Modal";
import { NumberInput } from "../ui/NumberInput";
import { TabsBar } from "../ui/TabsBar";
import { NagToggleGroup } from "./NagToggleGroup";
import type { NagCategory, NagCategoryId } from "./nagCategories";
import {
	categoryMembers,
	NAG_CATEGORIES,
	nagCategoryId,
	optionsForCategory,
} from "./nagCategories";
import { hasNagSymbol, nagSymbolStr } from "./nagSymbols";
import "./CommentDialog.css";
import "./AnnotationDialog.css";
import "./EditMoveDialog.css";

export type EditMovePane = "comment" | "annotations";

interface EditMoveDialogProps {
	moveLabel: string;
	initialComment: string;
	tags: CommentTag[];
	clockTag: "clk" | "clkc";
	initialNags: number[];
	activePane: EditMovePane;
	onSave: (result: {
		comment: string | null;
		tags: CommentTag[];
		nags: number[];
	}) => void;
	onCancel: () => void;
}

const CLOCK_RE = /^(\d+):(\d{1,2}):(\d{1,2}(?:\.\d+)?)$/;
const READONLY_TAGS = new Set(["%eval", "%csl", "%cal"]);
const CLOCK_COMPONENTS = [0, 1, 2];

const visibleCategories = NAG_CATEGORIES.filter((category) =>
	category.options.some((option) => hasNagSymbol(option.nag)),
);

function sortedUnique(nags: Iterable<number>): number[] {
	return [...new Set(nags)].sort((a, b) => a - b);
}

function initialCollapsedState(
	initialNags: number[],
): Record<NagCategoryId, boolean> {
	const state: Record<NagCategoryId, boolean> = {
		move_assessment: true,
		positional_eval: true,
		time_trouble: true,
		other: true,
	};
	for (const category of NAG_CATEGORIES) {
		if (
			category.kind === "single" &&
			categoryMembers(category, initialNags).length > 1
		) {
			state[category.id] = false;
		}
	}
	return state;
}

function conflictHint(category: NagCategory, members: number[]): string {
	const glyphs = members.map((n) => nagSymbolStr(n) || `$${n}`).join(", ");
	return `Imported game has multiple ${category.conflictNoun} NAGs (${glyphs}). Click one to keep only it.`;
}

function rawComment(comment: string, tags: CommentTag[]) {
	const ordered = [...tags].sort((a, b) => a.key.localeCompare(b.key));
	const prefix = ordered.map((tag) => `[${tag.key} ${tag.value}]`).join(" ");
	return [prefix, comment.trim()].filter(Boolean).join(" ");
}

function clockParts(value: string) {
	const match = CLOCK_RE.exec(value.trim());
	if (match) return [match[1], match[2], match[3]];

	const parts = value.trim().split(":");
	return [parts[0] ?? "", parts[1] ?? "", parts[2] ?? ""];
}

export function EditMoveDialog(props: EditMoveDialogProps) {
	const dispatch = useDispatch();
	const [activePane, setActivePane] = createSignal<EditMovePane>(
		props.activePane,
	);
	const [text, setText] = createSignal(props.initialComment);
	const [tags, setTags] = createSignal(props.tags.map((tag) => ({ ...tag })));
	const [clockDrafts, setClockDrafts] = createSignal<Record<number, string[]>>(
		Object.fromEntries(
			props.tags
				.map((tag, index) => [tag, index] as const)
				.filter(([tag]) => tag.key === "%clk" || tag.key === "%clkc")
				.map(([tag, index]) => [index, clockParts(tag.value)]),
		),
	);
	const [rawMode, setRawMode] = createSignal(false);
	const [workingNags, setWorkingNags] = createSignal<number[]>(
		sortedUnique(props.initialNags),
	);
	const [collapsed, setCollapsed] = createSignal<
		Record<NagCategoryId, boolean>
	>(initialCollapsedState(props.initialNags));

	function updateTag(index: number, value: string) {
		setTags((current) =>
			current.map((tag, i) => (i === index ? { ...tag, value } : tag)),
		);
	}

	function addClock() {
		if (tags().some((tag) => tag.key === "%clk" || tag.key === "%clkc")) return;
		setTags((current) => [
			...current,
			{ key: `%${props.clockTag}`, value: "0:00:00" },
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

	function formatClock(parts: string[]) {
		const hours = parts[0] || "0";
		const minutes = (parts[1] || "0").padStart(2, "0");
		const seconds = (parts[2] || "0").padStart(2, "0");
		return `${hours}:${minutes}:${seconds}`;
	}

	function currentTags() {
		return tags().map((tag, index) => {
			if (tag.key !== "%clk" && tag.key !== "%clkc") return tag;
			return { ...tag, value: clockDraft(index, tag.value).join(":") };
		});
	}

	function handleOptionClick(category: NagCategory, nag: number) {
		const current = workingNags();

		if (category.kind === "multi") {
			setWorkingNags(
				current.includes(nag)
					? current.filter((n) => n !== nag)
					: sortedUnique([...current, nag]),
			);
			return;
		}

		if (!collapsed()[category.id]) {
			setWorkingNags(
				sortedUnique([
					...current.filter(
						(n) => !hasNagSymbol(n) || nagCategoryId(n) !== category.id,
					),
					nag,
				]),
			);
			setCollapsed((prev) => ({ ...prev, [category.id]: true }));
			return;
		}

		if (current.includes(nag)) {
			setWorkingNags(current.filter((n) => n !== nag));
		} else {
			setWorkingNags(
				sortedUnique([
					...current.filter(
						(n) => !hasNagSymbol(n) || nagCategoryId(n) !== category.id,
					),
					nag,
				]),
			);
		}
	}

	function save() {
		const orderedTags = currentTags()
			.map((tag, index) =>
				tag.key === "%clk" || tag.key === "%clkc"
					? { ...tag, value: formatClock(clockDraft(index, tag.value)) }
					: tag,
			)
			.sort((a, b) => a.key.localeCompare(b.key));
		props.onSave({
			comment: text().trim() || null,
			tags: orderedTags,
			nags: workingNags(),
		});
	}

	useAction({
		id: "move-edit.save",
		run: save,
		allowInEditable: true,
	});
	useAction({ id: "dialog.cancel", run: props.onCancel });

	return (
		<Modal
			onClose={() => dispatch("dialog.cancel")}
			class="edit-move-dialog"
			ariaLabel={`Edit move ${props.moveLabel}`}
		>
			<h2 class="edit-move-dialog__title">Edit move - {props.moveLabel}</h2>
			<TabsBar
				value={activePane()}
				onChange={(pane) => setActivePane(pane as EditMovePane)}
				tabs={[
					{ id: "comment", label: "Comment" },
					{ id: "annotations", label: "Annotations" },
				]}
			/>
			<div class="edit-move-dialog__body">
				<div
					class="edit-move-dialog__panel"
					classList={{
						"edit-move-dialog__panel--hidden": activePane() !== "comment",
					}}
					role="tabpanel"
					aria-label="Comment"
				>
					<div class="comment-dialog__content">
						<Show
							when={!rawMode()}
							fallback={
								<div class="comment-dialog__raw-wrap">
									<textarea
										class="comment-dialog__input comment-dialog__input--raw"
										value={rawComment(text(), currentTags())}
										readonly
									/>
									<div class="comment-dialog__raw-overlay" aria-hidden="true">
										<For
											each={[...tags()].sort((a, b) =>
												a.key.localeCompare(b.key),
											)}
										>
											{(tag) => (
												<span class="comment-dialog__raw-tag">
													[{tag.key} {tag.value}]{" "}
												</span>
											)}
										</For>
										<span>{text().trim()}</span>
									</div>
								</div>
							}
						>
							<textarea
								class="comment-dialog__input"
								value={text()}
								onInput={(e) => setText(e.currentTarget.value)}
								autofocus={activePane() === "comment"}
								placeholder="Add a comment..."
							/>
							<Show when={tags().length > 0}>
								<div class="comment-dialog__chips">
									<For each={tags().map((_, tagIndex) => tagIndex)}>
										{(tagIndex) => {
											const tag = tags()[tagIndex];
											const clock = tag.key === "%clk" || tag.key === "%clkc";
											const readonly = READONLY_TAGS.has(tag.key);
											const chipClass = clock
												? "comment-dialog__annotation-chip--clock"
												: tag.key === "%eval"
													? "comment-dialog__annotation-chip--eval"
													: undefined;
											return (
												<Chip
													class={chipClass}
													label={tag.key}
													locked={readonly}
													lockIcon={
														<LockIcon size={12} title="Read-only annotation" />
													}
												>
													<Show
														when={clock}
														fallback={
															<Show
																when={readonly}
																fallback={
																	<input
																		class="comment-dialog__generic-input"
																		value={tag.value}
																		onInput={(e) =>
																			updateTag(tagIndex, e.currentTarget.value)
																		}
																	/>
																}
															>
																<span>{tag.value}</span>
															</Show>
														}
													>
														<div class="comment-dialog__clock-fields">
															<For each={CLOCK_COMPONENTS}>
																{(component) => (
																	<div class="comment-dialog__clock-field">
																		<span class="comment-dialog__clock-label">
																			{["hh", "mm", "ss"][component]}
																		</span>
																		<NumberInput
																			ariaLabel={`${tag.key} ${["hours", "minutes", "seconds"][component]}`}
																			defaultValue={
																				clockDraft(tagIndex, tag.value)[
																					component
																				]
																			}
																			min={0}
																			step={component === 2 ? 0.1 : 1}
																			onInput={(value) =>
																				updateClock(tagIndex, component, value)
																			}
																		/>
																	</div>
																)}
															</For>
														</div>
													</Show>
													<Show when={!readonly}>
														<IconButton
															size="sm"
															class="comment-dialog__tag-remove"
															title={`Remove ${tag.key}`}
															aria-label={`Remove ${tag.key}`}
															onClick={() => removeTag(tagIndex)}
														>
															<DeleteIcon size={12} />
														</IconButton>
													</Show>
												</Chip>
											);
										}}
									</For>
								</div>
							</Show>
							<Show
								when={
									!tags().some(
										(tag) => tag.key === "%clk" || tag.key === "%clkc",
									)
								}
							>
								<Button
									class="comment-dialog__add-clock"
									variant="cancel"
									onClick={addClock}
								>
									Add clocks
								</Button>
							</Show>
						</Show>
						<Show
							when={
								text().trim() === "" &&
								(props.initialComment !== "" || props.tags.length > 0)
							}
						>
							<div class="comment-dialog__hint">
								Clearing the text and tags removes the comment.
							</div>
						</Show>
					</div>
					<Button
						class="comment-dialog__mode-button"
						variant="cancel"
						onClick={() => setRawMode(!rawMode())}
					>
						<Show
							when={rawMode()}
							fallback={
								<>
									<CodeIcon size={14} /> Show raw comment
								</>
							}
						>
							<EditIcon size={14} /> Edit comment
						</Show>
					</Button>
				</div>
				<div
					class="edit-move-dialog__panel"
					classList={{
						"edit-move-dialog__panel--hidden": activePane() !== "annotations",
					}}
					role="tabpanel"
					aria-label="Annotations"
				>
					<div class="annotation-dialog__body">
						<For each={visibleCategories}>
							{(category) => (
								<NagToggleGroup
									category={category}
									options={optionsForCategory(category)}
									selected={categoryMembers(category, workingNags())}
									conflict={
										category.kind === "single" && !collapsed()[category.id]
									}
									conflictHint={conflictHint(
										category,
										categoryMembers(category, workingNags()),
									)}
									onClick={(nag) => handleOptionClick(category, nag)}
								/>
							)}
						</For>
					</div>
					<div class="annotation-dialog__hint">
						Only annotations with visible symbols can be added here. Other
						imported NAGs are preserved and are removed only by clearing
						annotations.
					</div>
					<Button
						variant="danger"
						disabled={workingNags().length === 0}
						onClick={() => setWorkingNags([])}
					>
						Remove all
					</Button>
				</div>
			</div>
			<div class="edit-move-dialog__actions">
				<Button variant="cancel" onClick={() => dispatch("dialog.cancel")}>
					Cancel
				</Button>
				<Button variant="primary" onClick={() => dispatch("move-edit.save")}>
					Save
				</Button>
			</div>
		</Modal>
	);
}
