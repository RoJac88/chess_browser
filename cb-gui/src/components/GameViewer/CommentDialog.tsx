import { createSignal, onMount, onCleanup, Show, For } from "solid-js";
import { Modal } from "../ui/Modal";
import { Button } from "../ui/Button";
import { LockIcon, CodeIcon, EditIcon } from "../icons";
import { Chip } from "../ui/Chip";
import { NumberInput } from "../ui/NumberInput";
import type { CommentTag } from "../../types";
import "./CommentDialog.css";

interface CommentDialogProps {
	moveLabel: string;
	initialComment: string;
	tags: CommentTag[];
	onSave: (result: { comment: string | null; tags: CommentTag[] }) => void;
	onCancel: () => void;
}

const CLOCK_RE = /^(\d+):(\d{1,2}):(\d{1,2}(?:\.\d+)?)$/;
const READONLY_TAGS = new Set(["%eval", "%csl", "%cal"]);
const CLOCK_COMPONENTS = [0, 1, 2];

function rawComment(comment: string, tags: CommentTag[]) {
	const ordered = orderedTags(tags);
	const prefix = ordered.map((tag) => `[${tag.key} ${tag.value}]`).join(" ");
	return [prefix, comment.trim()].filter(Boolean).join(" ");
}

function orderedTags(tags: CommentTag[]) {
	return [...tags].sort((a, b) => a.key.localeCompare(b.key));
}

function clockParts(value: string) {
	const match = CLOCK_RE.exec(value.trim());
	if (match) return [match[1], match[2], match[3]];

	const parts = value.trim().split(":");
	return [parts[0] ?? "", parts[1] ?? "", parts[2] ?? ""];
}

export function CommentDialog(props: CommentDialogProps) {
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

	function updateTag(index: number, value: string) {
		setTags((current) =>
			current.map((tag, i) => (i === index ? { ...tag, value } : tag)),
		);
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

	function handleKeyDown(e: KeyboardEvent) {
		if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) {
			e.preventDefault();
			save();
		}
	}

	function save() {
		const ordered = currentTags()
			.map((tag, index) =>
				tag.key === "%clk" || tag.key === "%clkc"
					? { ...tag, value: formatClock(clockDraft(index, tag.value)) }
					: tag,
			)
			.sort((a, b) => a.key.localeCompare(b.key));
		const comment = text().trim() || null;
		props.onSave({ comment, tags: ordered });
	}

	onMount(() => {
		window.addEventListener("keydown", handleKeyDown);
		onCleanup(() => window.removeEventListener("keydown", handleKeyDown));
	});

	return (
		<Modal
			onClose={props.onCancel}
			class="comment-dialog"
			ariaLabel={`Comment on ${props.moveLabel}`}
		>
			<div class="comment-dialog__title">Edit comment - {props.moveLabel}</div>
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
								<For each={orderedTags(currentTags())}>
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
						autofocus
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
																		clockDraft(tagIndex, tag.value)[component]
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
										</Chip>
									);
								}}
							</For>
						</div>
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
			<div class="comment-dialog__footer">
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
				<div class="comment-dialog__actions">
					<Button variant="primary" onClick={save}>
						Save
					</Button>
					<Button variant="cancel" onClick={props.onCancel}>
						Cancel
					</Button>
				</div>
			</div>
		</Modal>
	);
}
