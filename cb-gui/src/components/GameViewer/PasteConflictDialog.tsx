import { ChoiceDialog } from "../ui/ChoiceDialog";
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
		<ChoiceDialog
			title="The pasted game diverges here"
			ariaLabel="The pasted game diverges here"
			onClose={props.onCancel}
			children={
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
			}
			options={[
				{
					label: (
						<>
							As variation
							<span class="choice-dialog__option-hint">
								Keep your game; add the pasted moves as a variation
							</span>
						</>
					),
					disabled: !props.canInsertVariation,
					title: props.canInsertVariation
						? undefined
						: "Maximum variation nesting depth reached",
					onSelect: props.onInsertAsVariation,
				},
				{
					variant: "primary",
					label: (
						<>
							As mainline (replace)
							<span class="choice-dialog__option-hint">
								Continue your game with the pasted moves; current moves become a
								variation
							</span>
						</>
					),
					onSelect: props.onInsertAsMainline,
				},
			]}
		/>
	);
}
