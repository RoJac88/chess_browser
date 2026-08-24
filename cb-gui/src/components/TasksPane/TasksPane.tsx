import { For, Show } from "solid-js";
import { type TasksFilter, useTasks } from "../../stores/tasksStore";
import { pluralize } from "../../utils";
import { Button } from "../ui/Button";
import { EmptyState } from "../ui/EmptyState";
import { TaskList } from "./TaskRow";
import "./TasksPane.css";

const FILTERS: { id: TasksFilter; label: string }[] = [
	{ id: "all", label: "All" },
	{ id: "active", label: "Active" },
	{ id: "completed", label: "Completed" },
	{ id: "errors", label: "Errors" },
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
				<fieldset class="tasks-pane__filters">
					<For each={FILTERS}>
						{(filter) => (
							<button
								type="button"
								class="tasks-pane__filter"
								classList={{
									"tasks-pane__filter--active": store.filter() === filter.id,
								}}
								onClick={() => store.setFilter(filter.id)}
							>
								{filter.label}
							</button>
						)}
					</For>
				</fieldset>
				<Button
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
