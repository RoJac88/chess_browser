import { FilePickerDialog } from "./FilePickerDialog";

interface DatabasePickerDialogProps {
	initialPath: string | null;
	fallbackPath?: string | null;
	onSelect: (path: string) => void;
	onClose: () => void;
}

export function DatabasePickerDialog(props: DatabasePickerDialogProps) {
	return (
		<FilePickerDialog
			mode="database"
			initialPath={props.initialPath}
			fallbackPath={props.fallbackPath}
			onSelect={props.onSelect}
			onClose={props.onClose}
		/>
	);
}
