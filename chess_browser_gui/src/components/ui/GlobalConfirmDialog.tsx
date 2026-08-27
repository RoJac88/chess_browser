import { Show } from "solid-js";
import { useAction, useConfirmDialog } from "../../actions";
import { ConfirmDialog } from "./ConfirmDialog";

export function GlobalConfirmDialog() {
	const { pendingConfirm, confirm, cancel } = useConfirmDialog();

	useAction({
		id: "dialog.confirm",
		when: () => !!pendingConfirm(),
		run: confirm,
	});
	useAction({
		id: "dialog.cancel",
		when: () => !!pendingConfirm(),
		run: cancel,
	});

	return (
		<Show when={pendingConfirm()}>
			{(req) => (
				<ConfirmDialog
					title="Confirm"
					message={req().message}
					confirmLabel="OK"
					danger
					registerActions={false}
					onConfirm={confirm}
					onCancel={cancel}
				/>
			)}
		</Show>
	);
}
