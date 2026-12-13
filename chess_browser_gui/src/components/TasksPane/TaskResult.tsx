import { For, type JSX, Show } from "solid-js";
import type {
	CompactionResult,
	Task,
	TrackerRunReport,
	VerifyReport,
} from "../../commands";
import { formatBytes } from "../../lib/format";
import {
	type AnalysisTaskResult,
	summarizeAnalysisResult,
} from "../../lib/taskSummary";
import { ImportResult } from "../ImportResult";
import { StatusMessage } from "../ui/StatusMessage";
import "./TasksPane.css";

interface TaskResultProps {
	task: Task;
}

function VerifyReportView(props: { report: VerifyReport; deep: boolean }) {
	const broken = () => props.report.files.filter((f) => !f.ok);
	return (
		<div class="task-result">
			<p class="task-result__summary">
				{broken().length === 0
					? props.deep
						? `All checks passed (${props.report.recordsChecked.toLocaleString()} records decoded).`
						: "Structure checks passed."
					: `${broken().length} file(s) failed verification.`}
			</p>
			<Show when={broken().length > 0}>
				<div class="task-result__table">
					<For each={broken()}>
						{(file) => (
							<div class="task-result__row">
								<span class="task-result__name">{file.path}</span>
								<span class="task-result__value">
									{file.problem ?? "failed"}
								</span>
							</div>
						)}
					</For>
				</div>
			</Show>
		</div>
	);
}

function CompactResultView(props: { report: CompactionResult }) {
	const merged = () => props.report.indexes.filter((i) => i.merged);
	return (
		<div class="task-result">
			<Show
				when={merged().length > 0}
				fallback={<p class="task-result__summary">Nothing to merge.</p>}
			>
				<For each={merged()}>
					{(index) => (
						<p class="task-result__summary">
							Merged <strong>{index.name}</strong> ({index.segmentsBefore} →{" "}
							{index.segmentsAfter} segments · {formatBytes(index.bytesAfter)})
						</p>
					)}
				</For>
			</Show>
			<Show when={props.report.tombstonesCleared}>
				<p class="task-result__summary">Cleared deleted-game markers.</p>
			</Show>
			<Show when={props.report.filtersBackfilled > 0}>
				<p class="task-result__summary">
					Backfilled {props.report.filtersBackfilled} missing key filter
					{props.report.filtersBackfilled === 1 ? "" : "s"}.
				</p>
			</Show>
		</div>
	);
}

function CountView(props: { text: string }) {
	return <p class="task-result__summary">{props.text}</p>;
}

function TrackerRunResultView(props: { report: TrackerRunReport }) {
	const outcome = () => props.report.outcome;
	const ran = () => {
		const value = outcome();
		if (typeof value === "object" && value !== null && "ran" in value) {
			return value.ran;
		}
		return null;
	};
	return (
		<div class="task-result">
			<Show when={outcome() === "fresh"}>
				<p class="task-result__summary">
					Tracker was not due, so nothing was imported.
				</p>
			</Show>
			<Show when={outcome() === "alreadyRunning"}>
				<p class="task-result__summary">
					Tracker was already running elsewhere; skipped.
				</p>
			</Show>
			<Show when={ran()}>
				{(stats) => (
					<p class="task-result__summary">
						Imported <strong>{stats().added.toLocaleString()}</strong> game
						{stats().added === 1 ? "" : "s"} ({stats().fetched.toLocaleString()}{" "}
						fetched · {stats().skipped.toLocaleString()} skipped
						{stats().complete ? "" : " · partial"}).
					</p>
				)}
			</Show>
		</div>
	);
}

function MigrationResultView(props: {
	report: { migrated?: boolean; fromVersion?: number };
}) {
	return (
		<CountView
			text={
				props.report.migrated
					? "Database upgraded to the current format."
					: "Database is already at the current format."
			}
		/>
	);
}

/** Renders the kind-specific result payload of a finished task. */
export function TaskResult(props: TaskResultProps): JSX.Element {
	const result = () => props.task.result;
	return (
		<Show when={result() != null}>
			<Show
				when={
					props.task.kind === "import-pgn" ||
					props.task.kind === "import-transfer"
				}
			>
				<ImportResult result={result() as never} />
			</Show>
			<Show
				when={props.task.kind === "verify" || props.task.kind === "verify-deep"}
			>
				<VerifyReportView
					report={result() as VerifyReport}
					deep={props.task.kind === "verify-deep"}
				/>
			</Show>
			<Show when={props.task.kind === "compact"}>
				<CompactResultView report={result() as CompactionResult} />
			</Show>
			<Show when={props.task.kind === "migrate"}>
				<MigrationResultView report={result() as { migrated?: boolean }} />
			</Show>
			<Show when={props.task.kind === "vacuum"}>
				<CountView
					text={`Reclaimed ${formatBytes(Number(result()))} from metadata.db.`}
				/>
			</Show>
			<Show when={props.task.kind === "reindex"}>
				<CountView
					text={
						((result() as string[])?.length ?? 0) > 0
							? `Rebuilt ${(result() as string[]).join(", ")}.`
							: "No indexes needed rebuilding."
					}
				/>
			</Show>
			<Show when={props.task.kind === "purge"}>
				<CountView
					text={`Removed ${Number(result()).toLocaleString()} games.`}
				/>
			</Show>
			<Show when={props.task.kind === "tracker-run"}>
				<TrackerRunResultView report={result() as TrackerRunReport} />
			</Show>
			<Show when={props.task.kind === "engine-analysis"}>
				<AnalysisResultView result={result() as AnalysisTaskResult} />
			</Show>
		</Show>
	);
}

function AnalysisResultView(props: { result: AnalysisTaskResult }) {
	return (
		<div class="task-result">
			<CountView text={summarizeAnalysisResult(props.result)} />
			<Show when={props.result.referenceNote}>
				<StatusMessage variant="info" class="status-message--inline">
					{props.result.referenceNote}
				</StatusMessage>
			</Show>
			<For each={props.result.failed ?? []}>
				{(line) => (
					<StatusMessage variant="danger" class="status-message--inline">
						{line}
					</StatusMessage>
				)}
			</For>
		</div>
	);
}

export function TaskErrorView(props: { error?: string | null }) {
	return (
		<Show when={props.error}>
			<StatusMessage variant="danger" class="status-message--inline">
				{props.error}
			</StatusMessage>
		</Show>
	);
}

/** Detail content shown inside a task row (error message + result). */
export function TaskDetailsSection(props: { task: Task }) {
	return (
		<div class="task-details">
			<TaskErrorView error={props.task.error} />
			<TaskResult task={props.task} />
		</div>
	);
}
