import { createSignal } from "solid-js";
import { useAction, useDialogActions, useDispatch } from "../../actions";
import { CheckboxRow } from "../ui/CheckboxRow";
import { ConfirmDialog } from "../ui/ConfirmDialog";

interface ClearAnnotationsDialogProps {
	onConfirm: (selections: {
		nags: boolean;
		variations: boolean;
		comments: boolean;
	}) => void;
	onCancel: () => void;
}

export function ClearAnnotationsDialog(props: ClearAnnotationsDialogProps) {
	const dispatch = useDispatch();
	const [nags, setNags] = createSignal(false);
	const [variations, setVariations] = createSignal(false);
	const [comments, setComments] = createSignal(false);

	const collectAndConfirm = () => {
		props.onConfirm({
			nags: nags(),
			variations: variations(),
			comments: comments(),
		});
	};

	useAction({ id: "annotations.clear.confirm", run: collectAndConfirm });
	useDialogActions({ cancel: props.onCancel });

	return (
		<ConfirmDialog
			title="Clear annotations"
			message="Select what to remove from all moves in the game."
			confirmLabel="Clear"
			danger
			registerActions={false}
			onConfirm={() => dispatch("annotations.clear.confirm")}
			onCancel={() => dispatch("dialog.cancel")}
		>
			<div class="checkbox-list">
				<CheckboxRow
					checked={nags()}
					onChange={setNags}
					label="NAGs (!, ?, !!, etc.)"
				/>
				<CheckboxRow
					checked={variations()}
					onChange={setVariations}
					label="Variations (keep main line only)"
				/>
				<CheckboxRow
					checked={comments()}
					onChange={setComments}
					label="Comments"
				/>
			</div>
		</ConfirmDialog>
	);
}
