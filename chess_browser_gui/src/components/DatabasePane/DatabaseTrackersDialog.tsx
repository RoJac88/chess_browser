import { createMemo, createSignal, For, onMount, Show } from "solid-js";
import { useAction } from "../../actions";
import {
	associateTracker,
	type DatabaseTracker,
	disassociateTracker,
	extractError,
	listTrackers,
	type Tracker,
} from "../../commands";
import { runTrackers } from "../../lib/trackerTasks";
import { isActiveStatus, useTasks } from "../../stores/tasksStore";
import { DeleteIcon, NewGameIcon, PlayIcon } from "../icons";
import { Badge } from "../ui/Badge";
import { Button } from "../ui/Button";
import { CheckboxRow } from "../ui/CheckboxRow";
import { DialogFooter } from "../ui/DialogFooter";
import { DialogHeader } from "../ui/DialogHeader";
import { IconButton } from "../ui/IconButton";
import { Modal } from "../ui/Modal";
import { Section } from "../ui/Section";
import { SelectField } from "../ui/SelectField";
import { StatusMessage } from "../ui/StatusMessage";
import "./DatabaseTrackersDialog.css";

function formatTimestamp(seconds: number | null): string {
	if (seconds == null) return "never";
	return new Date(seconds * 1000).toLocaleString();
}

function targetLabel(row: DatabaseTracker): string {
	return row.resourceType === "broadcast_games" ? row.target : `@${row.target}`;
}

function statusOf(row: DatabaseTracker): {
	variant: "success" | "warning" | "neutral" | "danger";
	label: string;
} {
	if (row.isRunning) return { variant: "warning", label: "Running" };
	if (row.lastError != null) return { variant: "danger", label: "Error" };
	if (row.lastRunAt == null) return { variant: "neutral", label: "Never run" };
	if (row.isDue) return { variant: "warning", label: "Due" };
	return { variant: "success", label: "Up to date" };
}

function metaText(row: DatabaseTracker): string {
	const parts = [`${row.gamesImportedTotal} imported`];
	parts.push(
		row.lastRunAt == null
			? "never run"
			: `last run ${formatTimestamp(row.lastRunAt)}`,
	);
	if (row.nextAttemptAt != null) {
		parts.push(`retry at ${formatTimestamp(row.nextAttemptAt)}`);
	}
	if (row.consecutiveFailures > 0) {
		parts.push(
			`${row.consecutiveFailures} failure${row.consecutiveFailures === 1 ? "" : "s"}`,
		);
	}
	return parts.join(" · ");
}

export function DatabaseTrackersDialog(props: {
	path: string;
	name: string;
	trackers: DatabaseTracker[];
	onChanged: () => void;
	onOpenSettings: () => void;
	onClose: () => void;
}) {
	// The header close button dispatches the shared `dialog.cancel` action.
	useAction({ id: "dialog.cancel", run: props.onClose });

	const { tasks } = useTasks();
	const [allTrackers, setAllTrackers] = createSignal<Tracker[]>([]);
	const [selected, setSelected] = createSignal<Set<number>>(new Set());
	const [newTrackerId, setNewTrackerId] = createSignal<number | null>(null);
	const [loading, setLoading] = createSignal(true);
	const [busy, setBusy] = createSignal(false);
	const [error, setError] = createSignal<string | null>(null);

	const load = async () => {
		try {
			setAllTrackers(await listTrackers());
		} catch {
			// listTrackers toasts; keep the previous view.
		} finally {
			setLoading(false);
		}
	};

	onMount(() => {
		void load();
	});

	// A tracker is "running" when the backend reports a live lease (covers CLI
	// runs) or when this app has an active task for it.
	const runningTrackerIds = createMemo(() => {
		const ids = new Set(
			props.trackers.filter((row) => row.isRunning).map((row) => row.trackerId),
		);
		for (const task of tasks()) {
			if (
				task.kind === "tracker-run" &&
				isActiveStatus(task.status) &&
				task.payload?.type === "trackerRun"
			) {
				ids.add(task.payload.trackerId);
			}
		}
		return ids;
	});

	const isRunning = (trackerId: number) => runningTrackerIds().has(trackerId);

	const runnable = createMemo(() =>
		props.trackers.filter(
			(row) => row.isDue && !runningTrackerIds().has(row.trackerId),
		),
	);

	const associatedIds = createMemo(
		() => new Set(props.trackers.map((row) => row.trackerId)),
	);
	const available = createMemo(() =>
		allTrackers().filter((tracker) => !associatedIds().has(tracker.id)),
	);

	const toggleSelected = (trackerId: number, checked: boolean) => {
		setSelected((prev) => {
			const next = new Set(prev);
			if (checked) next.add(trackerId);
			else next.delete(trackerId);
			return next;
		});
	};

	const selectedRunnable = createMemo(() =>
		runnable().filter((row) => selected().has(row.trackerId)),
	);

	const run = (rows: DatabaseTracker[]) => {
		void runTrackers(
			rows.map((row) => ({ trackerId: row.trackerId, name: row.name })),
			props.path,
		);
	};

	const associate = async () => {
		const id = newTrackerId();
		if (id == null) return;
		setBusy(true);
		setError(null);
		try {
			await associateTracker(id, props.path);
			setNewTrackerId(null);
			props.onChanged();
		} catch (e) {
			setError(extractError(e).message);
		} finally {
			setBusy(false);
		}
	};

	const remove = async (trackerId: number) => {
		setBusy(true);
		setError(null);
		try {
			await disassociateTracker(trackerId, props.path);
			props.onChanged();
		} catch (e) {
			setError(extractError(e).message);
		} finally {
			setBusy(false);
		}
	};

	const runningCount = createMemo(
		() => props.trackers.filter((row) => isRunning(row.trackerId)).length,
	);

	return (
		<Modal
			wide
			busy={busy()}
			onClose={props.onClose}
			ariaLabel="Database trackers"
		>
			<DialogHeader
				title="Trackers"
				subtitle={props.name}
				close={props.onClose}
			/>
			<div class="dialog__body database-trackers__body">
				<Show when={error()}>
					<StatusMessage
						variant="danger"
						title="Tracker operation failed"
						onDismiss={() => setError(null)}
					>
						{error()}
					</StatusMessage>
				</Show>

				<Section
					title="Associated trackers"
					description="Trackers importing into this database."
				>
					<Show when={loading()}>
						<div class="database-trackers__loading">
							<div class="spinner" />
						</div>
					</Show>

					<Show when={!loading() && props.trackers.length === 0}>
						<p class="database-trackers__empty">
							No trackers are associated with this database yet.
						</p>
					</Show>

					<Show when={!loading() && props.trackers.length > 0}>
						<div class="database-trackers__list">
							<For each={props.trackers}>
								{(row) => {
									const status = statusOf(row);
									const running = () => isRunning(row.trackerId);
									return (
										<div
											class="database-trackers__row"
											title={row.lastError ?? undefined}
										>
											<CheckboxRow
												checked={selected().has(row.trackerId)}
												onChange={(checked) =>
													toggleSelected(row.trackerId, checked)
												}
												ariaLabel={`Select ${row.name}`}
											/>
											<div class="database-trackers__main">
												<div class="database-trackers__title">
													<span class="database-trackers__name">
														{row.name}
													</span>
													<Badge variant="neutral">
														{row.provider === "lichess"
															? "Lichess"
															: "Chess.com"}
													</Badge>
													<Badge variant="neutral">
														{row.resourceType === "broadcast_games"
															? "Broadcast"
															: "Player games"}
													</Badge>
													<Badge variant={status.variant}>{status.label}</Badge>
												</div>
												<span class="database-trackers__target">
													{targetLabel(row)}
												</span>
												<span class="database-trackers__meta">
													{metaText(row)}
												</span>
											</div>
											<div class="database-trackers__actions">
												<Show
													when={running()}
													fallback={
														<IconButton
															size="sm"
															title={row.isDue ? "Run" : "Up to date"}
															aria-label={`Run ${row.name}`}
															disabled={!row.isDue}
															onClick={() => run([row])}
														>
															<PlayIcon size={12} />
														</IconButton>
													}
												>
													<span
														class="spinner spinner--mini"
														role="status"
														title="Running"
														aria-label={`${row.name} is running`}
													/>
												</Show>
												<IconButton
													size="sm"
													variant="danger"
													title={
														running()
															? "Cannot remove a running tracker"
															: "Remove association"
													}
													aria-label={`Remove ${row.name}`}
													disabled={running()}
													onClick={() => void remove(row.trackerId)}
												>
													<DeleteIcon size={12} />
												</IconButton>
											</div>
										</div>
									);
								}}
							</For>
						</div>
						<div class="database-trackers__run-actions">
							<Button
								size="sm"
								disabled={selectedRunnable().length === 0}
								onClick={() => run(selectedRunnable())}
							>
								Rerun selected ({selectedRunnable().length})
							</Button>
							<Button
								size="sm"
								disabled={runnable().length === 0}
								onClick={() => run(runnable())}
							>
								Rerun all
							</Button>
							<Show when={runningCount() > 0}>
								<span class="database-trackers__running">
									<span class="spinner spinner--mini" />
									Running {runningCount()}…
								</span>
							</Show>
						</div>
					</Show>
				</Section>

				<Section
					title="Add existing tracker"
					description="Associate another tracker with this database."
				>
					<Show
						when={available().length > 0}
						fallback={
							<p class="database-trackers__empty">
								Every tracker is already associated.
							</p>
						}
					>
						<div class="database-trackers__add">
							<SelectField<number>
								options={available().map((tracker) => tracker.id)}
								optionValue={(id) => id}
								optionTextValue={(id) =>
									allTrackers().find((tracker) => tracker.id === id)?.name ??
									String(id)
								}
								optionLabel={(id) =>
									allTrackers().find((tracker) => tracker.id === id)?.name ??
									`Tracker ${id}`
								}
								value={newTrackerId()}
								onChange={setNewTrackerId}
								placeholder="Choose a tracker…"
								ariaLabel="Tracker to associate"
							/>
							<Button
								variant="primary"
								size="sm"
								disabled={newTrackerId() == null}
								onClick={() => void associate()}
							>
								Associate
							</Button>
						</div>
					</Show>
					<Button
						variant="ghost"
						size="sm"
						class="database-trackers__new"
						onClick={props.onOpenSettings}
					>
						<NewGameIcon size={13} />
						New tracker…
					</Button>
				</Section>
			</div>
			<DialogFooter>
				<Button variant="cancel" onClick={props.onClose}>
					Close
				</Button>
			</DialogFooter>
		</Modal>
	);
}
