import { createEffect, createSignal, onCleanup } from "solid-js";
import { useAction, useDispatch } from "../actions";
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

interface ImportTiming {
	totalMs: number;
	gameCount: number;
}

function formatDuration(durationMs: number): string {
	let seconds = Math.round(durationMs / 1000);
	const hours = Math.floor(seconds / 3600);
	seconds %= 3600;
	const minutes = Math.floor(seconds / 60);
	seconds %= 60;

	const parts: string[] = [];
	if (hours > 0) parts.push(`${hours}h`);
	if (minutes > 0 || hours > 0) parts.push(`${minutes}min`);
	parts.push(`${seconds}s`);
	return parts.join(" ");
}

export function GameTransferDialog(props: GameTransferDialogProps) {
	const dispatch = useDispatch();
	const [timing, setTiming] = createSignal<ImportTiming | null>(null);
	let preparingStartedAt: number | null = null;
	let copyDialogShownAt: number | null = null;
	let confirmedAt: number | null = null;
	let completedAt: number | null = null;

	createEffect(() => {
		const state = props.state;
		if (state === "calculating" && preparingStartedAt === null) {
			preparingStartedAt = performance.now();
		}
		if (
			state === "confirm" &&
			preparingStartedAt !== null &&
			copyDialogShownAt === null
		) {
			copyDialogShownAt = performance.now();
		}
		if (
			state === "result" &&
			confirmedAt !== null &&
			completedAt === null
		) {
			completedAt = performance.now();
			const preparationMs =
				copyDialogShownAt === null || preparingStartedAt === null
					? 0
					: copyDialogShownAt - preparingStartedAt;
			setTiming({
				totalMs: preparationMs + (completedAt - confirmedAt),
				gameCount: count(),
			});
		}
	});

	onCleanup(() => {
		preparingStartedAt = null;
		copyDialogShownAt = null;
		confirmedAt = null;
		completedAt = null;
		setTiming(null);
	});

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
	const confirm = () => {
		if (confirmedAt === null) confirmedAt = performance.now();
		props.onConfirm();
	};
	useAction({ id: "game-transfer.confirm", run: confirm });
	useAction({ id: "game-transfer.cancel", run: props.onClose });
	useAction({ id: "game-transfer.abort", run: () => props.onAbort?.() });
	const timingContent = () => {
		const value = timing();
		if (!value) return null;
		const average =
			value.gameCount > 0
				? (value.totalMs / value.gameCount).toFixed(1)
				: "0.0";
		return (
			<div class="import-result__timing">
				<div>Total time: {formatDuration(value.totalMs)}</div>
				<div>Average: {average}ms/game</div>
			</div>
		);
	};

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
				<>
					{timingContent()}
					<ImportResult
						result={props.reports ?? undefined}
						error={props.error ?? undefined}
					/>
				</>
			}
			onConfirm={() => dispatch("game-transfer.confirm")}
			onClose={() => dispatch("game-transfer.cancel")}
			onAbort={() => dispatch("game-transfer.abort")}
			ariaLabel="Copy games"
		/>
	);
}
