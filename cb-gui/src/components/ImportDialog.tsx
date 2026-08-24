import { Show } from "solid-js";
import { useAction, useDispatch } from "../actions";
import type { ImportProgressDto, IngestReport } from "../commands";
import { ImportResult } from "./ImportResult";
import { ImportFlowDialog } from "./ui/ImportFlowDialog";
import { StatusMessage } from "./ui/StatusMessage";

interface ImportDialogProps {
	dbName: string;
	pgnFiles: { name: string }[];
	state: "confirm" | "importing" | "cancelling" | "result";
	result?: IngestReport[];
	error?: string;
	progress?: ImportProgressDto;
	onConfirm: () => void;
	onClose: () => void;
	onAbort?: () => void;
}

export function ImportDialog(props: ImportDialogProps) {
	const dispatch = useDispatch();
	useAction({ id: "explorer.import-confirm", run: props.onConfirm });
	useAction({ id: "explorer.import-cancel", run: props.onClose });
	useAction({ id: "explorer.import-abort", run: () => props.onAbort?.() });
	const progressValue = () => {
		const progress = props.progress;
		if (!progress || progress.totalWork <= 0) return undefined;
		return (progress.completedWork / progress.totalWork) * 100;
	};

	const progressText = () => {
		const progress = props.progress;
		if (!progress) {
			return (
				<p class="dialog__text">
					Importing <strong>{props.pgnFiles.length}</strong> PGN file
					{props.pgnFiles.length !== 1 ? "s" : ""} into{" "}
					<strong>{props.dbName}</strong>...
				</p>
			);
		}

		const message =
			progress.phase === "opening"
				? "Opening file..."
				: progress.phase === "parsing"
					? "Parsing games..."
					: progress.phase === "persisting"
						? "Writing games to database..."
						: "Finalizing import...";
		return (
			<p class="dialog__text">
				File <strong>{progress.fileIndex + 1}</strong> of{" "}
				<strong>{progress.totalFiles}</strong>: {message}{" "}
				<strong>{progress.file}</strong>({progress.completedWork} of{" "}
				{progress.totalWork})
			</p>
		);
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
				<>
					{progressText()}
					<Show when={props.progress?.error}>
						<StatusMessage variant="danger" class="status-message--inline">
							{props.progress!.error}
						</StatusMessage>
					</Show>
					<Show
						when={
							!props.progress?.error && (props.progress?.errorCount ?? 0) > 0
						}
					>
						<StatusMessage variant="danger" class="status-message--inline">
							{props.progress!.errorCount} error(s) so far
						</StatusMessage>
					</Show>
				</>
			}
			progress={progressValue()}
			resultTitle={props.error ? "Import failed" : "Import complete"}
			resultContent={<ImportResult result={props.result} error={props.error} />}
			onConfirm={() => dispatch("explorer.import-confirm")}
			onClose={() => dispatch("explorer.import-cancel")}
			onAbort={() => dispatch("explorer.import-abort")}
			ariaLabel="Import PGN files"
		/>
	);
}
