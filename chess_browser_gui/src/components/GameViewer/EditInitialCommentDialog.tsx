import { createSignal } from "solid-js";
import { useAction, useDispatch } from "../../actions";
import { Button } from "../ui/Button";
import { Modal } from "../ui/Modal";
import "./EditInitialCommentDialog.css";

interface EditInitialCommentDialogProps {
	initialComment: string;
	onSave: (comment: string | null) => void;
	onCancel: () => void;
}

export function EditInitialCommentDialog(props: EditInitialCommentDialogProps) {
	const dispatch = useDispatch();
	const [text, setText] = createSignal(props.initialComment);

	function save() {
		props.onSave(text().trim() || null);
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
				<textarea
					class="edit-initial-comment-dialog__input"
					value={text()}
					onInput={(e) => setText(e.currentTarget.value)}
					autofocus
					placeholder="Add a comment..."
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
