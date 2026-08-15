import { createSignal } from "solid-js";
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
	const [nags, setNags] = createSignal(false);
	const [variations, setVariations] = createSignal(false);
	const [comments, setComments] = createSignal(false);

	const confirm = () => {
		props.onConfirm({
			nags: nags(),
			variations: variations(),
			comments: comments(),
		});
	};

	return (
		<ConfirmDialog
			title="Clear annotations"
			message="Select what to remove from all moves in the game."
			confirmLabel="Clear"
			danger
			confirmShortcut
			onConfirm={confirm}
			onClose={props.onCancel}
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
				<CheckboxRow checked={comments()} onChange={setComments} label="Comments" />
			</div>
		</ConfirmDialog>
	);
}
