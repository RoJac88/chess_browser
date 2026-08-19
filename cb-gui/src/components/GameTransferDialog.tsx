import type { GameTransferReport, ImportProgressDto } from "../commands";
import { pluralize } from "../utils";
import type {
	GameTransferDestination,
	GameTransferPayload,
} from "../gameTransfer";
import { ImportResult } from "./ImportResult";
import { ImportFlowDialog } from "./ui/ImportFlowDialog";

interface GameTransferDialogProps {
	transfer: GameTransferPayload;
	destination: GameTransferDestination;
	state: "calculating" | "confirm" | "importing" | "cancelling" | "result";
	reports?: GameTransferReport[] | null;
	error?: string | null;
	progress?: ImportProgressDto;
	onConfirm: () => void;
	onClose: () => void;
	onAbort?: () => void;
}

export function GameTransferDialog(props: GameTransferDialogProps) {
	const progressValue = () => {
		const progress = props.progress;
		if (!progress || progress.totalWork <= 0) return undefined;
		return (progress.completedWork / progress.totalWork) * 100;
	};

	const importingContent = () => {
		const progress = props.progress;
		if (!progress) {
			return (
				<p class="dialog__text">
					Importing <strong>{count()}</strong> {pluralize(count(), "game")} into{" "}
					<strong>{props.destination.name}</strong>...
				</p>
			);
		}
		const message =
			progress.phase === "opening"
				? "Preparing source..."
				: progress.phase === "parsing"
					? "Parsing games..."
					: progress.phase === "persisting"
						? "Writing games to database..."
						: "Finalizing import...";
		return (
			<p class="dialog__text">
				{message} <strong>{progress.file}</strong>
				({progress.completedWork} of {progress.totalWork})
			</p>
		);
	};
	const count = () =>
		props.transfer.sources.reduce((total, source) => total + source.count, 0);
	const sourceLabel = () =>
		props.transfer.sources.map((source) => source.sourceName).join(", ");

	return (
		<ImportFlowDialog
			state={props.state}
			calculatingTitle="Preparing games for import..."
			calculatingContent={
				<p class="dialog__text">Preparing games for import...</p>
			}
			confirmTitle="Copy games"
			confirmContent={
				<p class="dialog__text">
					Import <strong>{count()}</strong> {pluralize(count(), "game")} from{" "}
					<strong>{sourceLabel()}</strong> into{" "}
					<strong>{props.destination.name}</strong>?
				</p>
			}
			confirmLabel="Copy"
			autoConfirmMs={15000}
			importingTitle="Importing games..."
			importingContent={importingContent()}
			progress={progressValue()}
			resultTitle={props.error ? "Import failed" : "Import complete"}
			resultContent={
				<ImportResult
					result={props.reports ?? undefined}
					error={props.error ?? undefined}
				/>
			}
			onConfirm={props.onConfirm}
			onClose={props.onClose}
			onAbort={props.onAbort}
			ariaLabel="Copy games"
		/>
	);
}
