import { Show } from "solid-js";
import { type TasksFilter, useTasks } from "../../stores/tasksStore";
import { pluralize } from "../../utils";
import { Button } from "../ui/Button";
import { EmptyState } from "../ui/EmptyState";
import { SegmentedControl, type SegmentOption } from "../ui/SegmentedControl";
import { TaskList } from "./TaskRow";
import "./TasksPane.css";

const FILTERS: SegmentOption<TasksFilter>[] = [
	{ value: "all", label: "All" },
	{ value: "active", label: "Active" },
	{ value: "completed", label: "Completed" },
	{ value: "errors", label: "Errors" },
];

const EMPTY_HINTS: Record<TasksFilter, string> = {
	all: "No tasks yet. Imports and maintenance operations will appear here.",
	active: "No active tasks.",
	completed: "No completed tasks.",
	errors: "No failed tasks.",
};

export function TasksPane() {
	const store = useTasks();

	return (
		<div class="tasks-pane">
			<div class="tasks-pane__toolbar">
				<SegmentedControl
					size="sm"
					ariaLabel="Show tasks"
					options={FILTERS}
					value={store.filter()}
					onChange={store.setFilter}
				/>
				<Button
					size="sm"
					disabled={!store.hasFinished()}
					onClick={() => void store.clearFinished()}
					title="Remove all finished tasks from the list"
				>
					Clear finished
				</Button>
			</div>

			<div class="tasks-pane__list">
				<Show
					when={store.filteredTasks().length > 0}
					fallback={<EmptyState message={EMPTY_HINTS[store.filter()]} />}
				>
					<TaskList tasks={store.filteredTasks()} />
				</Show>
			</div>

			<Show when={store.activeCount() > 0}>
				<p class="tasks-pane__footer">
					{store.activeCount()} active {pluralize(store.activeCount(), "task")}{" "}
					— the app stays usable while they run.
				</p>
			</Show>
		</div>
	);
}
