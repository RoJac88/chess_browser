import { Show } from "solid-js";
import { useConfirmDialog } from "../../actions";
import { ConfirmDialog } from "./ConfirmDialog";

export function GlobalConfirmDialog() {
	const { pendingConfirm, confirm, cancel } = useConfirmDialog();

	return (
		<Show when={pendingConfirm()}>
			{(req) => (
				<ConfirmDialog
					title="Confirm"
					message={req().message}
					confirmLabel="OK"
					danger
					onConfirm={confirm}
					onClose={cancel}
				/>
			)}
		</Show>
	);
}
