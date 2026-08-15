import { ChoiceDialog } from "../ui/ChoiceDialog";

interface InsertMoveDialogProps {
	uci: string;
	canInsertVariation: boolean;
	onInsertAsMainline: () => void;
	onInsertAsVariation: () => void;
	onCancel: () => void;
}

export function InsertMoveDialog(props: InsertMoveDialogProps) {
	return (
		<ChoiceDialog
			class="choice-dialog--mono-title"
			title={`Insert move: ${props.uci.substring(0, 2)}-${props.uci.substring(2, 4)}`}
			ariaLabel="Insert move"
			onClose={props.onCancel}
			options={[
				{
					label: "As new variation",
					disabled: !props.canInsertVariation,
					title: props.canInsertVariation
						? undefined
						: "Maximum variation nesting depth reached",
					onSelect: props.onInsertAsVariation,
				},
				{
					variant: "primary",
					label: "As mainline (replace)",
					onSelect: props.onInsertAsMainline,
				},
			]}
		/>
	);
}
