import { Show } from "solid-js";
import type { FsEntry } from "../../commands";
import { FilePickerDialog } from "../FilePickerDialog";

interface DbPickersProps {
	importOpen: boolean;
	exportOpen: boolean;
	excludePath: string;
	fallbackPath: string | null;
	onImportPick: (paths: string[]) => void;
	onImportClose: () => void;
	onExportPick: (path: string) => void;
	onExportClose: () => void;
}

/** The import (multi-select) and export (single-select) file pickers. */
export function DbPickers(props: DbPickersProps) {
	const filter = (e: FsEntry) =>
		e.entry_type === "directory" ||
		e.entry_type === "database" ||
		e.entry_type === "pgn_file";
	return (
		<>
			<Show when={props.importOpen}>
				<FilePickerDialog
					title="Import databases"
					initialPath={null}
					fallbackPath={props.fallbackPath}
					filter={filter}
					selectableTypes={["database", "pgn_file"]}
					emptyMessage="No databases here"
					multiSelect
					excludePaths={[props.excludePath]}
					onSelect={() => {}}
					onSelectMultiple={props.onImportPick}
					onClose={props.onImportClose}
				/>
			</Show>
			<Show when={props.exportOpen}>
				<FilePickerDialog
					title="Export selection"
					initialPath={null}
					fallbackPath={props.fallbackPath}
					filter={filter}
					selectableTypes={["database", "pgn_file"]}
					emptyMessage="No destinations here"
					excludePaths={[props.excludePath]}
					onSelect={props.onExportPick}
					onClose={props.onExportClose}
				/>
			</Show>
		</>
	);
}
