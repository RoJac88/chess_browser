import { createEffect, createSignal, onCleanup } from "solid-js";
import type { DatabaseTracker, OpenDatabase } from "../../../commands";
import { listDatabaseTrackers } from "../../../commands";
import { isActiveStatus, useTasks } from "../../../stores/tasksStore";

/** Trackers attached to the open database: list, due count and run state.
 * Reloads on every database switch and polls so runs started by the CLI
 * (or another window) surface here too. */
export function useDatabaseTrackers(props: { database: OpenDatabase }) {
	const [trackers, setTrackers] = createSignal<DatabaseTracker[]>([]);
	const { tasks } = useTasks();

	const dueCount = () => trackers().filter((row) => row.isDue).length;

	// A tracker is busy when the GUI has an active run task for it or the
	// backend reports a live lease (which also covers CLI runs).
	const runBusy = () =>
		trackers().some((row) => row.isRunning) ||
		tasks().some(
			(task) =>
				task.kind === "tracker-run" &&
				isActiveStatus(task.status) &&
				task.targetPath === props.database.path,
		);

	// Only CBDB databases can be associated with trackers.
	const canTrack = () => props.database.kind === "chess_browser";

	const refresh = async () => {
		if (!canTrack()) {
			setTrackers([]);
			return;
		}
		try {
			setTrackers(await listDatabaseTrackers(props.database.path));
		} catch {
			setTrackers([]);
		}
	};

	createEffect(() => {
		props.database.path;
		void refresh();
		const interval = window.setInterval(() => {
			void refresh();
		}, 5000);
		onCleanup(() => window.clearInterval(interval));
	});

	return { trackers, dueCount, runBusy, canTrack, refresh };
}
