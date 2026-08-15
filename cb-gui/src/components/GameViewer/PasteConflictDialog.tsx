import { Button } from "../ui/Button";
import { Modal } from "../ui/Modal";
import "./PasteConflictDialog.css";

interface PasteConflictDialogProps {
	ply: number;
	bufferSan: string;
	pastedSan: string;
	canInsertVariation: boolean;
	onInsertAsMainline: () => void;
	onInsertAsVariation: () => void;
	onCancel: () => void;
}

function moveLabel(ply: number, san: string): string {
	const isWhite = ply % 2 === 0;
	const moveNumber = Math.floor(ply / 2) + 1;
	return isWhite ? `${moveNumber}. ${san}` : `${moveNumber}... ${san}`;
}

export function PasteConflictDialog(props: PasteConflictDialogProps) {
	return (
		<Modal
			onClose={props.onCancel}
			class="paste-conflict"
			ariaLabel="The pasted game diverges here"
		>
			<div class="paste-conflict__title">The pasted game diverges here</div>
			<div class="paste-conflict__moves">
				<div class="paste-conflict__move">
					<span class="paste-conflict__move-label">Your game:</span>{" "}
					{moveLabel(props.ply, props.bufferSan)}
				</div>
				<div class="paste-conflict__move">
					<span class="paste-conflict__move-label">Pasted:</span>{" "}
					{moveLabel(props.ply, props.pastedSan)}
				</div>
			</div>
			<div class="paste-conflict__options">
				<Button
					variant="default"
					class="paste-conflict__button"
					disabled={!props.canInsertVariation}
					title={
						props.canInsertVariation
							? undefined
							: "Maximum variation nesting depth reached"
					}
					onClick={props.onInsertAsVariation}
				>
					As variation
					<span class="paste-conflict__button-hint">
						Keep your game; add the pasted moves as a variation
					</span>
				</Button>
				<Button
					variant="primary"
					class="paste-conflict__button"
					onClick={props.onInsertAsMainline}
				>
					As mainline (replace)
					<span class="paste-conflict__button-hint">
						Continue your game with the pasted moves; current moves become a
						variation
					</span>
				</Button>
			</div>
			<Button variant="ghost" class="paste-conflict__cancel" onClick={props.onCancel}>
				Cancel
			</Button>
		</Modal>
	);
}
