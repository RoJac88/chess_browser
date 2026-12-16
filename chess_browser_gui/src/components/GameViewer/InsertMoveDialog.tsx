import { useDispatch } from "../../actions";
import { ChoiceDialog } from "../ui/ChoiceDialog";

interface InsertMoveDialogProps {
	uci: string;
	canInsertVariation: boolean;
	onInsertAsMainline: () => void;
	onInsertAsVariation: () => void;
	onCancel: () => void;
}

export function InsertMoveDialog(props: InsertMoveDialogProps) {
	const dispatch = useDispatch();
	const moveLabel = (() => {
		const uci = props.uci;
		const from = uci.substring(0, 2);
		const to = uci.substring(2, 4);
		if (uci.length > 4) {
			return `${from}-${to}=${uci.substring(4).toUpperCase()}`;
		}
		return `${from}-${to}`;
	})();

	return (
		<ChoiceDialog
			title="Insert move"
			subtitle={
				<>
					Where should <span class="code-chip">{moveLabel}</span> go?
				</>
			}
			onClose={() => dispatch("move.cancel-insert")}
			options={[
				{
					label: "As new variation",
					disabled: !props.canInsertVariation,
					title: props.canInsertVariation
						? undefined
						: "Maximum variation nesting depth reached",
					onSelect: () => dispatch("move.insert-variation"),
				},
				{
					variant: "primary",
					label: "As mainline (replace)",
					onSelect: () => dispatch("move.insert-mainline"),
				},
			]}
		/>
	);
}
