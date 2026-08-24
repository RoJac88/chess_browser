import { ConfirmDialog } from "./ui/ConfirmDialog";

interface PurgeDialogProps {
	dbName: string;
	onConfirm: () => void;
	onCancel: () => void;
}

/**
 * Intent confirmation for purging soft-deleted games. The purge itself runs
 * as a background task; progress and results surface in the Tasks tab.
 */
export function PurgeDialog(props: PurgeDialogProps) {
	return (
		<ConfirmDialog
			title="Remove deleted games"
			message={
				<>
					Permanently remove all soft-deleted games from{" "}
					<strong>{props.dbName}</strong>? This cannot be undone. Their game
					records and indexes are freed.
				</>
			}
			confirmLabel="Remove"
			danger
			onConfirm={props.onConfirm}
			onCancel={props.onCancel}
		/>
	);
}
