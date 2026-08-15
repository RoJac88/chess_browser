import { Show } from "solid-js";
import type { ImportProgressDto, IngestReport } from "../commands";
import { ImportResult } from "./ImportResult";
import { ImportFlowDialog } from "./ui/ImportFlowDialog";
import { StatusMessage } from "./ui/StatusMessage";

interface ImportDialogProps {
	dbName: string;
	pgnFiles: { name: string }[];
	state: "confirm" | "importing" | "result";
	result?: IngestReport[];
	error?: string;
	progress?: ImportProgressDto;
	onConfirm: () => void;
	onClose: () => void;
}

export function ImportDialog(props: ImportDialogProps) {
	const progressValue = () => {
		const progress = props.progress;
		if (!progress || progress.total <= 0) return undefined;
		return ((progress.done ? progress.index + 1 : progress.index) / progress.total) * 100;
	};

	return (
		<ImportFlowDialog
			state={props.state}
			confirmTitle="Import PGN files"
			confirmContent={
				<p class="dialog__text">
					Import <strong>{props.pgnFiles.length}</strong> PGN file
					{props.pgnFiles.length !== 1 ? "s" : ""} into{" "}
					<strong>{props.dbName}</strong>?
				</p>
			}
			confirmLabel="Import"
			importingTitle="Importing..."
			importingContent={
				<Show
					when={props.progress}
					fallback={
						<p class="dialog__text">
							Importing <strong>{props.pgnFiles.length}</strong> PGN file
							{props.pgnFiles.length !== 1 ? "s" : ""} into{" "}
							<strong>{props.dbName}</strong>...
						</p>
					}
				>
					<p class="dialog__text">
						Importing file <strong>{props.progress!.index + 1}</strong> of{" "}
						<strong>{props.progress!.total}</strong> — {props.progress!.file}
					</p>
					<Show when={props.progress!.error}>
						<StatusMessage variant="danger" class="status-message--inline">
							{props.progress!.error}
						</StatusMessage>
					</Show>
					<Show
						when={!props.progress!.error && props.progress!.errors.length > 0}
					>
						<StatusMessage variant="danger" class="status-message--inline">
							{props.progress!.errors.length} error(s) so far
						</StatusMessage>
					</Show>
				</Show>
			}
			progress={progressValue()}
			resultTitle={props.error ? "Import failed" : "Import complete"}
			resultContent={<ImportResult result={props.result} error={props.error} />}
			onConfirm={props.onConfirm}
			onClose={props.onClose}
			ariaLabel="Import PGN files"
		/>
	);
}
