import { Button } from "../ui/Button";
import { Modal } from "../ui/Modal";
import "./InsertMoveDialog.css";

interface InsertMoveDialogProps {
	uci: string;
	canInsertVariation: boolean;
	onInsertAsMainline: () => void;
	onInsertAsVariation: () => void;
	onCancel: () => void;
}

export function InsertMoveDialog(props: InsertMoveDialogProps) {
	return (
		<Modal onClose={props.onCancel} class="insert-move" ariaLabel="Insert move">
			<div class="insert-move__title">
				Insert move: {props.uci.substring(0, 2)}-{props.uci.substring(2, 4)}
			</div>
			<div class="insert-move__options">
				<Button
					variant="default"
					class="insert-move__button"
					disabled={!props.canInsertVariation}
					title={
						props.canInsertVariation
							? undefined
							: "Maximum variation nesting depth reached"
					}
					onClick={props.onInsertAsVariation}
				>
					As new variation
				</Button>
				<Button
					variant="primary"
					class="insert-move__button"
					onClick={props.onInsertAsMainline}
				>
					As mainline (replace)
				</Button>
			</div>
			<Button variant="ghost" class="insert-move__cancel" onClick={props.onCancel}>
				Cancel
			</Button>
		</Modal>
	);
}
