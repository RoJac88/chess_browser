import { ConfirmDialog } from "../ui/ConfirmDialog";

interface UnsavedChangesDialogProps {
	busy?: boolean;
	saving?: boolean;
	onDiscard: () => void;
	onSaveAndQuit: () => void;
	onCancel: () => void;
}

export function UnsavedChangesDialog(props: UnsavedChangesDialogProps) {
	return (
		<ConfirmDialog
			title="Unsaved changes"
			message="This game has unsaved changes. Close without saving?"
			confirmLabel="Discard changes"
			secondaryLabel="Save and quit"
			danger
			busy={props.busy}
			busyTitle={props.saving ? "Saving and closing" : "Closing window"}
			busyMessage={
				props.saving
					? "Saving changes and closing the game window."
					: "Discarding changes and closing the game window."
			}
			onConfirm={props.onDiscard}
			onSecondary={props.onSaveAndQuit}
			onClose={props.onCancel}
		/>
	);
}
