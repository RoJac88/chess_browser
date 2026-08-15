import { pluralize } from "../../utils";
import { ChoiceDialog } from "../ui/ChoiceDialog";

export type ClipboardSource = "system" | "app" | "both";

interface ClipboardSourceDialogProps {
	systemCount: number;
	appCount: number;
	pasting: boolean;
	onSelect: (source: ClipboardSource) => void;
	onClose: () => void;
}

export function ClipboardSourceDialog(props: ClipboardSourceDialogProps) {
	const systemLabel = () =>
		`System clipboard (${props.systemCount} ${pluralize(props.systemCount, "game")})`;
	const appLabel = () =>
		`App clipboard (${props.appCount} ${pluralize(props.appCount, "game")})`;
	const bothLabel = () => `Both (${props.systemCount + props.appCount} games)`;

	return (
		<ChoiceDialog
			busy={props.pasting}
			busyTitle="Pasting..."
			busyMessage="Importing games into the database..."
				wide
				title="Choose a paste source"
				description="The system clipboard and the app clipboard each hold different games. Which would you like to paste?"
				ariaLabel="Choose a paste source"
				onClose={props.onClose}
				options={[
					{
						label: (
							<>
								<span class="choice-dialog__option-title">{systemLabel()}</span>
								<span class="choice-dialog__option-detail">
									Contents copied to the OS clipboard (e.g. in another window)
								</span>
							</>
						),
						onSelect: () => props.onSelect("system"),
					},
					{
						label: (
							<>
								<span class="choice-dialog__option-title">{appLabel()}</span>
								<span class="choice-dialog__option-detail">
									Games copied in this app that the OS clipboard could not hold
								</span>
							</>
						),
						onSelect: () => props.onSelect("app"),
					},
					{
						variant: "primary",
						label: (
							<>
								<span class="choice-dialog__option-title">{bothLabel()}</span>
								<span class="choice-dialog__option-detail">
									Paste both, merging the games in one go
								</span>
							</>
						),
						onSelect: () => props.onSelect("both"),
					},
				]}
		/>
	);
}
