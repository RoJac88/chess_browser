import { useAction, useDispatch } from "../../actions";
import { ConfirmDialog } from "../ui/ConfirmDialog";

interface SwitchGameDialogProps {
	targetId: number;
	busy?: boolean;
	saving?: boolean;
	onSaveAndSwitch: () => void;
	onDiscard: () => void;
	onCancel: () => void;
}

/**
 * Dirty guard for switching games inside the viewer playlist. Mirrors
 * `UnsavedChangesDialog` (same action ids and busy handling) with
 * switch-specific copy.
 */
export function SwitchGameDialog(props: SwitchGameDialogProps) {
	const dispatch = useDispatch();
	useAction({
		id: "dialog.confirm",
		when: () => !props.busy,
		run: props.onSaveAndSwitch,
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
			message={`This game has unsaved changes. Switch to game #${props.targetId} without saving?`}
			confirmLabel="Save and switch"
			secondaryLabel="Discard changes"
			danger
			busy={props.busy}
			busyTitle={props.saving ? "Saving and switching" : "Switching game"}
			busyMessage={
				props.saving
					? "Saving changes and opening the selected game."
					: "Discarding changes and opening the selected game."
			}
			registerActions={false}
			onConfirm={() => dispatch("dialog.confirm")}
			onSecondary={() => dispatch("dialog.discard")}
			onCancel={() => dispatch("dialog.cancel")}
		/>
	);
}
