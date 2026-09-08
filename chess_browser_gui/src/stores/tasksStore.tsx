import type { ParentComponent } from "solid-js";
import {
	type Accessor,
	createContext,
	createEffect,
	createMemo,
	createSignal,
	onCleanup,
	useContext,
} from "solid-js";
import { events } from "../bindings";
import {
	cancelTask as cancelTaskCommand,
	clearFinishedTasks,
	createGameTransferTask,
	extractError,
	listTasks,
	removeTask as removeTaskCommand,
	startTask as startTaskCommand,
	type Task,
	type TaskStatus,
	type TransferSourceCommand,
} from "../commands";
import { summarizeTaskResult } from "../lib/taskSummary";
import { showError, showInfo, showSuccess } from "../notify";

/** Emitted on the window so the main area can switch to the Tasks tab. */
export const OPEN_TASKS_EVENT = "cb-open-tasks";

export function openTasksTab(): void {
	window.dispatchEvent(new CustomEvent(OPEN_TASKS_EVENT));
}

/** Total-game count above which an import gets the auto-confirm countdown. */
const AUTO_CONFIRM_THRESHOLD_GAMES = 10_000;
/** Regret window granted to massive imports before they auto-start. */
const AUTO_CONFIRM_MS = 15_000;

export interface GameTransferTaskParams {
	sources: TransferSourceCommand[];
	destinationKind: string;
	destinationPath: string;
	destinationPane: string | null;
	destinationName: string;
}

/**
 * Creates a game-transfer task, sizing the regret window to the import:
 * massive imports wait for confirmation behind a countdown while smaller
 * ones start immediately. `totalGames` must reflect the actual number of
 * games the sources resolve to (e.g. from `inspectGameTransfer`).
 */
export async function createGameTransferTaskAuto(
	params: GameTransferTaskParams,
	totalGames: number,
): Promise<Task> {
	const massive = totalGames > AUTO_CONFIRM_THRESHOLD_GAMES;
	const task = await createGameTransferTask({
		...params,
		autoConfirmMs: massive ? AUTO_CONFIRM_MS : undefined,
	});
	if (!massive) {
		await startTaskCommand(task.id);
	}
	return task;
}

export type TasksFilter = "all" | "active" | "completed" | "errors";

const FILTER_STORAGE_KEY = "tasks.filter";

function loadFilter(): TasksFilter {
	try {
		const saved = localStorage.getItem(FILTER_STORAGE_KEY);
		if (
			saved === "all" ||
			saved === "active" ||
			saved === "completed" ||
			saved === "errors"
		) {
			return saved;
		}
	} catch {
		// ignore
	}
	return "all";
}

export function isActiveStatus(status: TaskStatus): boolean {
	return (
		status === "awaiting-confirmation" ||
		status === "queued" ||
		status === "running" ||
		status === "cancelling"
	);
}

export interface TasksStoreValue {
	tasks: Accessor<Task[]>;
	filter: Accessor<TasksFilter>;
	setFilter: (filter: TasksFilter) => void;
	filteredTasks: Accessor<Task[]>;
	/** Number of non-terminal tasks (tab badge). */
	activeCount: Accessor<number>;
	hasFinished: Accessor<boolean>;
	/** Database paths with a queued/running/cancelling task. */
	busyPaths: Accessor<Set<string>>;
	isPathBusy: (path: string) => boolean;
	/** Wall-clock ticker, updates every 1s while active tasks exist. */
	now: Accessor<number>;
	start: (id: number) => Promise<void>;
	cancel: (id: number) => Promise<void>;
	remove: (id: number) => Promise<void>;
	clearFinished: () => Promise<void>;
	/** Insert or replace a task snapshot (e.g. right after creating one). */
	upsert: (task: Task) => void;
}

const TasksContext = createContext<TasksStoreValue>();

export function useTasks(): TasksStoreValue {
	const ctx = useContext(TasksContext);
	if (!ctx) throw new Error("useTasks must be used within <TasksProvider>");
	return ctx;
}

function createTasksStore(): TasksStoreValue {
	const [tasks, setTasks] = createSignal<Task[]>([]);
	const [filter, setFilterSignal] = createSignal<TasksFilter>(loadFilter());

	let hydrated = false;
	const previousStatuses = new Map<number, TaskStatus>();

	const setFilter = (next: TasksFilter) => {
		setFilterSignal(next);
		try {
			localStorage.setItem(FILTER_STORAGE_KEY, next);
		} catch {
			// ignore
		}
	};

	const mergeTask = (task: Task) => {
		const previous = previousStatuses.get(task.id);
		setTasks((list) => {
			const index = list.findIndex((t) => t.id === task.id);
			if (index < 0) return [task, ...list];
			const next = [...list];
			next[index] = task;
			return next;
		});
		previousStatuses.set(task.id, task.status);

		// State-change toasts; suppressed during initial hydration so a page
		// load does not replay history.
		if (!hydrated || previous == null || previous === task.status) return;
		const label = `${task.title} · ${task.targetName}`;
		const summary = summarizeTaskResult(task);
		switch (task.status) {
			case "running":
				showInfo("Started", label, { onClick: openTasksTab });
				break;
			case "failed":
				showError(`${label} failed`, summary ?? task.error ?? undefined, {
					onClick: openTasksTab,
				});
				break;
			case "cancelled":
				showInfo("Cancelled", label, { onClick: openTasksTab });
				break;
			case "completed":
				showSuccess("Finished", summary ? `${label} — ${summary}` : label, {
					onClick: openTasksTab,
				});
				break;
			default:
				break;
		}
	};

	void listTasks()
		.then((all) => {
			for (const task of all) mergeTask(task);
		})
		.catch((e) => showError("Could not load tasks", extractError(e).message))
		.finally(() => {
			hydrated = true;
		});

	events.taskUpdated
		.listen((event) => {
			mergeTask(event.payload);
		})
		.catch(() => {
			// event stream unavailable; the store still works via commands
		});

	events.taskRemoved
		.listen((event) => {
			const id = event.payload;
			setTasks((list) => list.filter((t) => t.id !== id));
			previousStatuses.delete(id);
		})
		.catch(() => {
			// event stream unavailable; the store still works via commands
		});

	const activeCount = () =>
		tasks().filter((t) => isActiveStatus(t.status)).length;

	const [now, setNow] = createSignal(Date.now());

	createEffect(() => {
		if (activeCount() === 0) return;
		setNow(Date.now());
		const id = setInterval(() => setNow(Date.now()), 1000);
		onCleanup(() => clearInterval(id));
	});

	const busyPaths = createMemo(
		() =>
			new Set(
				tasks()
					.filter(
						(t) =>
							t.targetPath &&
							(t.status === "queued" ||
								t.status === "running" ||
								t.status === "cancelling"),
					)
					.map((t) => t.targetPath as string),
			),
	);

	const filteredTasks = createMemo(() => {
		const current = filter();
		if (current === "all") return tasks();
		if (current === "active")
			return tasks().filter((t) => isActiveStatus(t.status));
		if (current === "completed")
			return tasks().filter((t) => t.status === "completed");
		return tasks().filter((t) => t.status === "failed");
	});

	return {
		tasks,
		filter,
		setFilter,
		filteredTasks,
		activeCount,
		hasFinished: () => tasks().some((t) => !isActiveStatus(t.status)),
		busyPaths,
		isPathBusy(path: string) {
			return busyPaths().has(path);
		},
		now,
		async start(id: number) {
			try {
				await startTaskCommand(id);
			} catch (e) {
				showError("Could not start task", extractError(e).message);
			}
		},
		async cancel(id: number) {
			try {
				await cancelTaskCommand(id);
			} catch (e) {
				showError("Could not cancel task", extractError(e).message);
			}
		},
		async remove(id: number) {
			try {
				await removeTaskCommand(id);
				setTasks((list) => list.filter((t) => t.id !== id));
				previousStatuses.delete(id);
			} catch (e) {
				showError("Could not remove task", extractError(e).message);
			}
		},
		async clearFinished() {
			try {
				await clearFinishedTasks();
				setTasks((list) => list.filter((t) => isActiveStatus(t.status)));
				for (const [id, status] of previousStatuses) {
					if (!isActiveStatus(status)) previousStatuses.delete(id);
				}
			} catch (e) {
				showError("Could not clear tasks", extractError(e).message);
			}
		},
		upsert: mergeTask,
	};
}

export const TasksProvider: ParentComponent = (props) => {
	const store = createTasksStore();
	return (
		<TasksContext.Provider value={store}>
			{props.children}
		</TasksContext.Provider>
	);
};
