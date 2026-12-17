import { createSignal, For, onMount, Show } from "solid-js";
import type { Task } from "../../commands";
import { formatList } from "../../lib/format";
import {
	formatDuration,
	formatTime,
	summarizeTaskResult,
} from "../../lib/taskSummary";
import { useTasks } from "../../stores/tasksStore";
import { ChevronDownIcon, CloseIcon } from "../icons";
import { Button } from "../ui/Button";
import { CircularTimer } from "../ui/CircularTimer";
import { IconButton } from "../ui/IconButton";
import { ProgressBar } from "../ui/ProgressBar";
import { TaskDetailsSection } from "./TaskResult";

interface TaskRowProps {
	task: Task;
}

const STATUS_LABELS: Record<Task["status"], string> = {
	"awaiting-confirmation": "Confirm",
	queued: "Queued",
	running: "Running",
	cancelling: "Cancelling…",
	completed: "Completed",
	failed: "Failed",
	cancelled: "Cancelled",
};

function sourceSummaryText(names: string[]): string | null {
	if (names.length === 0) return null;
	return `from ${formatList(names, 2)}`;
}

function ConfirmPanel(props: { task: Task }) {
	const store = useTasks();
	const remainingMs = () =>
		Math.max(0, (props.task.autoConfirmDeadline ?? 0) - Date.now());

	// A task whose countdown expired while no window was open starts as soon
	// as it becomes visible again.
	onMount(() => {
		if (
			props.task.autoConfirmDeadline != null &&
			remainingMs() <= 0 &&
			props.task.status === "awaiting-confirmation"
		) {
			void store.start(props.task.id);
		}
	});

	return (
		<div class="task-row__confirm">
			<p class="task-row__confirm-text">
				Start this operation now? It runs in the background and the window stays
				usable.
			</p>
			<div class="task-row__actions">
				<Button
					variant="primary"
					onClick={() => void store.start(props.task.id)}
				>
					Start import
				</Button>
				<Button
					variant="cancel"
					onClick={() => void store.cancel(props.task.id)}
				>
					Cancel
				</Button>
			</div>
			<Show when={props.task.autoConfirmDeadline != null}>
				<Show
					when={remainingMs() > 0}
					fallback={<span class="task-row__autoconfirm">Auto-confirming…</span>}
				>
					<div class="task-row__autoconfirm">
						<CircularTimer
							durationMs={remainingMs()}
							onComplete={() => void store.start(props.task.id)}
						/>
						<span>Auto-starts when the countdown ends</span>
					</div>
				</Show>
			</Show>
		</div>
	);
}

export function TaskRow(props: TaskRowProps) {
	const store = useTasks();
	const task = () => props.task;
	const [detailsOpen, setDetailsOpen] = createSignal(false);

	const isTerminal = () => !isActive();
	function isActive(): boolean {
		const status = task().status;
		return (
			status === "awaiting-confirmation" ||
			status === "queued" ||
			status === "running" ||
			status === "cancelling"
		);
	}

	const progressPercent = () => {
		const progress = task().progress;
		if (!progress || progress.total == null || progress.total <= 0)
			return undefined;
		return Math.min(100, (progress.current / progress.total) * 100);
	};

	const elapsed = () => {
		const t = task();
		const start = t.startedAt ?? t.createdAt;
		// Terminal tasks use their stored end time; active tasks tick via the
		// shared 1s wall-clock in tasksStore so the UI updates at least once
		// per second even between progress events.
		const end = t.endedAt ?? store.now();
		return formatDuration(end - start);
	};

	const resultSummary = () => summarizeTaskResult(task());

	const sourcesLine = () => {
		const payload = task().payload;
		if (!payload) return null;
		if (payload.type === "gameTransfer") {
			return sourceSummaryText(payload.sources.map((source) => source.name));
		}
		if (payload.type === "trackerRun") return null;
		if (payload.type === "gameAnalysis")
			return `${payload.engineName} · depth ${payload.depth}`;
		return sourceSummaryText(payload.files);
	};

	return (
		<article class="task-row" data-status={task().status}>
			<header class="task-row__header">
				<button
					type="button"
					class="task-row__expand"
					onClick={() => setDetailsOpen(!detailsOpen())}
					disabled={!isTerminal() && !task().error}
					title={detailsOpen() ? "Hide details" : "Show details"}
				>
					<ChevronDownIcon
						size={14}
						classList={{ "task-row__chevron--open": detailsOpen() }}
					/>
				</button>
				<div class="task-row__heading">
					<span class="task-row__title">{task().title}</span>
					<span class="task-row__target">{task().targetName}</span>
					<Show when={sourcesLine()}>
						<span class="task-row__sources">{sourcesLine()}</span>
					</Show>
				</div>
				<span class={`task-row__status task-row__status--${task().status}`}>
					{STATUS_LABELS[task().status]}
				</span>
				<Show when={isTerminal()}>
					<IconButton
						size="sm"
						class="task-row__remove"
						title="Remove from list"
						aria-label={`Remove ${task().title} from list`}
						onClick={() => void store.remove(task().id)}
					>
						<CloseIcon size={11} />
					</IconButton>
				</Show>
			</header>

			<Show when={task().status === "awaiting-confirmation"}>
				<ConfirmPanel task={task()} />
			</Show>

			<Show when={isActive() && task().status !== "awaiting-confirmation"}>
				<div class="task-row__progress">
					<ProgressBar value={progressPercent()} />
					<Show when={task().progress?.message}>
						<span class="task-row__message">{task().progress?.message}</span>
					</Show>
					<span class="task-row__meta">
						started {formatTime(task().startedAt ?? task().createdAt)} ·{" "}
						{elapsed()}
					</span>
				</div>
				<Show when={task().cancellable}>
					<div class="task-row__actions">
						<Button
							size="sm"
							onClick={() => void store.cancel(task().id)}
							disabled={task().status === "cancelling"}
						>
							{task().status === "cancelling" ? "Cancelling…" : "Abort"}
						</Button>
					</div>
				</Show>
			</Show>

			<Show when={isTerminal()}>
				<div class="task-row__done">
					<span class="task-row__summary">
						{resultSummary() ?? task().error}
					</span>
					<span class="task-row__meta">
						{formatTime(task().createdAt)} · took {elapsed()}
					</span>
				</div>
			</Show>

			<Show
				when={
					isTerminal() &&
					detailsOpen() &&
					(task().result != null || task().error)
				}
			>
				<TaskDetailsSection task={task()} />
			</Show>
		</article>
	);
}

export function TaskList(props: { tasks: Task[] }) {
	return <For each={props.tasks}>{(task) => <TaskRow task={task} />}</For>;
}
