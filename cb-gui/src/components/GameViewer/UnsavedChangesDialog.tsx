import { useAction, useDispatch } from "../../actions";
import { ConfirmDialog } from "../ui/ConfirmDialog";

interface UnsavedChangesDialogProps {
	busy?: boolean;
	saving?: boolean;
	onDiscard: () => void;
	onSaveAndQuit: () => void;
	onCancel: () => void;
}

export function UnsavedChangesDialog(props: UnsavedChangesDialogProps) {
	const dispatch = useDispatch();
	useAction({
		id: "dialog.confirm",
		when: () => !props.busy,
		run: props.onSaveAndQuit,
	});
	useAction({
		id: "dialog.cancel",
		when: () => !props.busy,
		run: props.onCancel,
	});
	useAction({
		id: "dialog.discard",
		when: () => !props.busy,
		run: props.onDiscard,
	});

	return (
		<ConfirmDialog
			title="Unsaved changes"
			message="This game has unsaved changes. Close without saving?"
			confirmLabel="Save and quit"
			secondaryLabel="Discard changes"
			danger
			busy={props.busy}
			busyTitle={props.saving ? "Saving and closing" : "Closing window"}
			busyMessage={
				props.saving
					? "Saving changes and closing the game window."
					: "Discarding changes and closing the game window."
			}
			registerActions={false}
			onConfirm={() => dispatch("dialog.confirm")}
			onSecondary={() => dispatch("dialog.discard")}
			onCancel={() => dispatch("dialog.cancel")}
		/>
	);
}
