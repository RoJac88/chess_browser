import { useAction, useDispatch } from "../../actions";
import type { CommentTag } from "../../commands";
import { createCommentEditor } from "../../lib/useCommentEditor";
import { Button } from "../ui/Button";
import { Modal } from "../ui/Modal";
import { CommentEditorPanel } from "./CommentEditorPanel";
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
	const editor = createCommentEditor(
		props.initialComment,
		props.initialTags,
		props.clockTag,
	);

	function save() {
		props.onSave({
			comment: editor.text().trim() || null,
			tags: editor.orderedTags(),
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
			class="edit-initial-comment-dialog"
			ariaLabel="Edit initial comment"
		>
			<h2 class="edit-initial-comment-dialog__title">Edit initial comment</h2>
			<div class="edit-initial-comment-dialog__body">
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
					autofocus
					initialComment={props.initialComment}
					initialTagsLength={props.initialTags.length}
				/>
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
