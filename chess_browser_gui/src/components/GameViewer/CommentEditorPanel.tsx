import { For, Show } from "solid-js";
import {
	CLOCK_COMPONENTS,
	hasClockTag,
	READONLY_TAGS,
	rawComment,
} from "../../lib/commentTags";
import { CodeIcon, DeleteIcon, EditIcon, LockIcon } from "../icons";
import { Button } from "../ui/Button";
import { Chip } from "../ui/Chip";
import { IconButton } from "../ui/IconButton";
import { NumberInput } from "../ui/NumberInput";

interface CommentEditorPanelProps {
	text: () => string;
	setText: (v: string) => void;
	tags: () => import("../../commands").CommentTag[];
	updateTag: (index: number, value: string) => void;
	addClock: () => void;
	removeTag: (index: number) => void;
	updateClock: (index: number, component: number, value: string) => void;
	clockDraft: (index: number, value: string) => string[];
	currentTags: () => import("../../commands").CommentTag[];
	rawMode: () => boolean;
	setRawMode: (v: boolean) => void;
	autofocus?: boolean;
	initialComment: string;
	initialTagsLength: number;
}

export function CommentEditorPanel(props: CommentEditorPanelProps) {
	return (
		<>
			<div class="comment-dialog__content">
				<Show
					when={!props.rawMode()}
					fallback={
						<div class="comment-dialog__raw-wrap">
							<textarea
								class="comment-dialog__input comment-dialog__input--raw"
								value={rawComment(props.text(), props.currentTags())}
								readonly
							/>
							<div class="comment-dialog__raw-overlay" aria-hidden="true">
								<For
									each={[...props.tags()].sort((a, b) =>
										a.key.localeCompare(b.key),
									)}
								>
									{(tag) => (
										<span class="comment-dialog__raw-tag">
											[{tag.key} {tag.value}]{" "}
										</span>
									)}
								</For>
								<span>{props.text().trim()}</span>
							</div>
						</div>
					}
				>
					<textarea
						class="comment-dialog__input"
						value={props.text()}
						onInput={(e) => props.setText(e.currentTarget.value)}
						autofocus={props.autofocus}
						placeholder="Add a comment..."
					/>
					<Show when={props.tags().length > 0}>
						<div class="comment-dialog__chips">
							<For each={props.tags().map((_, tagIndex) => tagIndex)}>
								{(tagIndex) => {
									const tag = props.tags()[tagIndex];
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
																	props.updateTag(
																		tagIndex,
																		e.currentTarget.value,
																	)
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
																		props.clockDraft(tagIndex, tag.value)[
																			component
																		]
																	}
																	min={0}
																	step={component === 2 ? 0.1 : 1}
																	onInput={(value) =>
																		props.updateClock(
																			tagIndex,
																			component,
																			value,
																		)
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
													onClick={() => props.removeTag(tagIndex)}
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
					<Show when={!hasClockTag(props.tags())}>
						<Button
							class="comment-dialog__add-clock"
							variant="cancel"
							onClick={props.addClock}
						>
							Add clocks
						</Button>
					</Show>
				</Show>
				<Show
					when={
						props.text().trim() === "" &&
						(props.initialComment !== "" || props.initialTagsLength > 0)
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
				onClick={() => props.setRawMode(!props.rawMode())}
			>
				<Show
					when={props.rawMode()}
					fallback={
						<>
							<CodeIcon size={14} /> Show raw comment
						</>
					}
				>
					<EditIcon size={14} /> Edit comment
				</Show>
			</Button>
		</>
	);
}
