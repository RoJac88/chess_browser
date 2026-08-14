import { ConfirmDialog } from "../ui/ConfirmDialog";

interface UnsavedChangesDialogProps {
	busy?: boolean;
	onDiscard: () => void;
	onCancel: () => void;
}

export function UnsavedChangesDialog(props: UnsavedChangesDialogProps) {
	return (
		<ConfirmDialog
			title="Unsaved changes"
			message="This game has unsaved changes. Close without saving?"
			confirmLabel="Discard changes"
			danger
			busy={props.busy}
			busyTitle="Closing window"
			busyMessage="Discarding changes and closing the game window."
			onConfirm={props.onDiscard}
			onClose={props.onCancel}
		/>
	);
}
