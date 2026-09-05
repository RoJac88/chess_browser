import { Show } from "solid-js";
import { formatList } from "../../lib/format";
import { NameInputDialog } from "../NameInputDialog";
import { PropertiesDialog } from "../PropertiesDialog";
import { PurgeDialog } from "../PurgeDialog";
import { SettingsModal } from "../SettingsModal";
import { ConfirmDialog } from "../ui/ConfirmDialog";

export interface FileExplorerDialogsProps {
	propertiesEntry: { path: string } | null;
	onPropertiesClose: () => void;
	purgeTarget: { name: string } | null;
	onPurgeConfirm: () => void;
	onPurgeCancel: () => void;
	newDbOpen: boolean;
	newPgnOpen: boolean;
	newFolderOpen: boolean;
	currentPath: string;
	onCreateDatabase: (name: string) => Promise<void>;
	onCreatePgnDatabase: (name: string) => Promise<void>;
	onCreateFolder: (name: string) => Promise<void>;
	onNewDbClose: () => void;
	onNewPgnClose: () => void;
	onNewFolderClose: () => void;
	renameTarget: { name: string } | null;
	onRenameSubmit: (name: string) => Promise<void>;
	onRenameCancel: () => void;
	deleteConfirm: { paths: string[]; labels: string[] } | null;
	deleting: boolean;
	onConfirmPermanentDelete: () => void;
	onDeleteCancel: () => void;
	settingsOpen: boolean;
	onSettingsClose: () => void;
}

/** Every modal the explorer can raise: properties, purge, the three
 * create-name dialogs, rename, permanent-delete confirmation, settings. */
export function FileExplorerDialogs(props: FileExplorerDialogsProps) {
	return (
		<>
			<Show when={props.propertiesEntry}>
				{(entry) => (
					<PropertiesDialog
						path={entry().path}
						onClose={props.onPropertiesClose}
					/>
				)}
			</Show>
			<Show when={props.purgeTarget}>
				{(target) => (
					<PurgeDialog
						dbName={target().name}
						onConfirm={props.onPurgeConfirm}
						onCancel={props.onPurgeCancel}
					/>
				)}
			</Show>
			<Show when={props.newDbOpen}>
				<NameInputDialog
					title="New database"
					submitLabel="Create"
					submittingLabel="Creating..."
					placeholder="database name"
					path={props.currentPath}
					onCreate={props.onCreateDatabase}
					onClose={props.onNewDbClose}
				/>
			</Show>
			<Show when={props.newPgnOpen}>
				<NameInputDialog
					title="New PGN database"
					submitLabel="Create"
					submittingLabel="Creating..."
					placeholder="pgn file name"
					path={props.currentPath}
					onCreate={props.onCreatePgnDatabase}
					onClose={props.onNewPgnClose}
				/>
			</Show>
			<Show when={props.newFolderOpen}>
				<NameInputDialog
					title="New folder"
					submitLabel="Create"
					submittingLabel="Creating..."
					placeholder="folder name"
					path={props.currentPath}
					onCreate={props.onCreateFolder}
					onClose={props.onNewFolderClose}
				/>
			</Show>
			<Show when={props.renameTarget}>
				{(target) => (
					<NameInputDialog
						title="Rename"
						submitLabel="Rename"
						submittingLabel="Renaming..."
						placeholder="new name"
						initialValue={target().name}
						onCreate={props.onRenameSubmit}
						onClose={props.onRenameCancel}
					/>
				)}
			</Show>
			<Show when={props.deleteConfirm}>
				{(pending) => (
					<ConfirmDialog
						title="Delete permanently?"
						message={
							<>
								Moving to the trash is not available here. Permanently delete{" "}
								<strong>{formatList(pending().labels, 3)}</strong>? This action
								cannot be undone.
							</>
						}
						confirmLabel="Delete permanently"
						busy={props.deleting}
						busyTitle="Deleting..."
						danger
						onConfirm={props.onConfirmPermanentDelete}
						onCancel={props.onDeleteCancel}
					/>
				)}
			</Show>
			<Show when={props.settingsOpen}>
				<SettingsModal onClose={props.onSettingsClose} />
			</Show>
		</>
	);
}
