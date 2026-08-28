import { createSignal, For, Show } from "solid-js";
import { useAction, useDispatch } from "../../actions";
import {
	CLOCK_COMPONENTS,
	clockParts,
	formatClockParts,
	hasClockTag,
	READONLY_TAGS,
	rawComment,
} from "../../lib/commentTags";
import type { CommentTag } from "../../types";
import { CodeIcon, DeleteIcon, EditIcon, LockIcon } from "../icons";
import { Button } from "../ui/Button";
import { Chip } from "../ui/Chip";
import { IconButton } from "../ui/IconButton";
import { Modal } from "../ui/Modal";
import { NumberInput } from "../ui/NumberInput";
import "./CommentDialog.css";
import "./EditInitialCommentDialog.css";

interface EditInitialCommentDialogProps {
	initialComment: string;
	initialTags: CommentTag[];
	clockTag: "clk" | "clkc";
	onSave: (result: { comment: string | null; tags: CommentTag[] }) => void;
	onCancel: () => void;
}

export function EditInitialCommentDialog(props: EditInitialCommentDialogProps) {
	const dispatch = useDispatch();
	const [text, setText] = createSignal(props.initialComment);
	const [tags, setTags] = createSignal(
		props.initialTags.map((tag) => ({ ...tag })),
	);
	const [clockDrafts, setClockDrafts] = createSignal<Record<number, string[]>>(
		Object.fromEntries(
			props.initialTags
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

	function save() {
		const orderedTags = tags()
			.map((tag, index) =>
				tag.key === "%clk" || tag.key === "%clkc"
					? { ...tag, value: formatClockParts(clockDraft(index, tag.value)) }
					: tag,
			)
			.sort((a, b) => a.key.localeCompare(b.key));
		props.onSave({ comment: text().trim() || null, tags: orderedTags });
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
			class="edit-initial-comment-dialog"
			ariaLabel="Edit initial comment"
		>
			<h2 class="edit-initial-comment-dialog__title">Edit initial comment</h2>
			<div class="edit-initial-comment-dialog__body">
				<div class="comment-dialog__content">
					<Show
						when={!rawMode()}
						fallback={
							<div class="comment-dialog__raw-wrap">
								<textarea
									class="comment-dialog__input comment-dialog__input--raw"
									value={rawComment(text(), tags())}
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
						<Show when={!hasClockTag(tags())}>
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
							(props.initialComment !== "" || props.initialTags.length > 0)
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
			<div class="edit-initial-comment-dialog__actions">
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
