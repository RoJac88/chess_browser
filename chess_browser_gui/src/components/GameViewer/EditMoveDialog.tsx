import { createSignal, For } from "solid-js";
import { useAction, useDispatch } from "../../actions";
import type { CommentTag } from "../../commands";
import {
	categoryMembers,
	hasNagSymbol,
	NAG_CATEGORIES,
	type NagCategory,
	type NagCategoryId,
	nagCategoryId,
	nagSymbolStr,
	optionsForCategory,
} from "../../lib/nagRegistry";
import { createCommentEditor } from "../../lib/useCommentEditor";
import { Button } from "../ui/Button";
import { Modal } from "../ui/Modal";
import { TabsBar } from "../ui/TabsBar";
import { CommentEditorPanel } from "./CommentEditorPanel";
import { NagToggleGroup } from "./NagToggleGroup";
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

export function EditMoveDialog(props: EditMoveDialogProps) {
	const dispatch = useDispatch();
	const [activePane, setActivePane] = createSignal<EditMovePane>(
		props.activePane,
	);
	const editor = createCommentEditor(
		props.initialComment,
		props.tags,
		props.clockTag,
	);
	const [workingNags, setWorkingNags] = createSignal<number[]>(
		sortedUnique(props.initialNags),
	);
	const [collapsed, setCollapsed] = createSignal<
		Record<NagCategoryId, boolean>
	>(initialCollapsedState(props.initialNags));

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
		props.onSave({
			comment: editor.text().trim() || null,
			tags: editor.orderedTags(),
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
					<CommentEditorPanel
						text={editor.text}
						setText={editor.setText}
						tags={editor.tags}
						updateTag={editor.updateTag}
						addClock={editor.addClock}
						removeTag={editor.removeTag}
						updateClock={editor.updateClock}
						clockDraft={editor.clockDraft}
						currentTags={editor.currentTags}
						rawMode={editor.rawMode}
						setRawMode={editor.setRawMode}
						autofocus={activePane() === "comment"}
						initialComment={props.initialComment}
						initialTagsLength={props.tags.length}
					/>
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
