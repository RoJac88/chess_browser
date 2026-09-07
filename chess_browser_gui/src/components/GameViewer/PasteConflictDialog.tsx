import { useAction, useDispatch } from "../../actions";
import type { NotationStyle } from "../../commands";
import { formatSan } from "../../lib/sanFormat";
import { useGameViewerConfig } from "../../stores/gameViewerConfigStore";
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

function moveLabel(
	ply: number,
	san: string,
	notationStyle: NotationStyle,
): string {
	const isWhite = ply % 2 === 0;
	const moveNumber = Math.floor(ply / 2) + 1;
	return isWhite
		? `${moveNumber}. ${formatSan(san, notationStyle)}`
		: `${moveNumber}... ${formatSan(san, notationStyle)}`;
}

export function PasteConflictDialog(props: PasteConflictDialogProps) {
	const dispatch = useDispatch();
	const gvConfig = useGameViewerConfig();
	useAction({ id: "game.paste-as-mainline", run: props.onInsertAsMainline });
	useAction({ id: "game.paste-as-variation", run: props.onInsertAsVariation });
	useAction({ id: "game.cancel-paste", run: props.onCancel });
	return (
		<ChoiceDialog
			title="The pasted game diverges here"
			ariaLabel="The pasted game diverges here"
			onClose={() => dispatch("game.cancel-paste")}
			children={
				<div class="paste-conflict__moves">
					<div class="paste-conflict__move">
						<span class="paste-conflict__move-label">Your game:</span>{" "}
						{moveLabel(props.ply, props.bufferSan, gvConfig.notationStyle())}
					</div>
					<div class="paste-conflict__move">
						<span class="paste-conflict__move-label">Pasted:</span>{" "}
						{moveLabel(props.ply, props.pastedSan, gvConfig.notationStyle())}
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
					onSelect: () => dispatch("game.paste-as-variation"),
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
					onSelect: () => dispatch("game.paste-as-mainline"),
				},
			]}
		/>
	);
}
