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
import {
	absoluteTime,
	lastRunText,
	relativeTime,
	sourceLabel,
	targetText,
} from "../../lib/trackerFormat";
import { runTrackers } from "../../lib/trackerTasks";
import { isActiveStatus, useTasks } from "../../stores/tasksStore";
import { DeleteIcon, NewGameIcon, PlayIcon } from "../icons";
import { TrackerDialog } from "../SettingsModal/TrackerDialog";
import { Button } from "../ui/Button";
import { IconButton } from "../ui/IconButton";
import { Modal } from "../ui/Modal";
import { Section } from "../ui/Section";
import { SelectField } from "../ui/SelectField";
import { StatusMessage } from "../ui/StatusMessage";
import {
	TrackerCard,
	type TrackerCardDetail,
	type TrackerCardStatus,
} from "../ui/TrackerCard/TrackerCard";
import "./DatabaseTrackersDialog.css";

function statusOf(row: DatabaseTracker, running: boolean): TrackerCardStatus {
	if (running) return { variant: "info", label: "Running" };
	if (row.lastError != null) return { variant: "danger", label: "Error" };
	if (row.lastRunAt == null) return { variant: "neutral", label: "Never run" };
	if (row.isDue) return { variant: "neutral", label: "Due" };
	return { variant: "success", label: "Up to date" };
}

function detailsOf(row: DatabaseTracker): TrackerCardDetail[] {
	const details: TrackerCardDetail[] = [
		{ text: `${row.gamesImportedTotal.toLocaleString()} imported` },
		{
			text: lastRunText(row.lastRunAt),
			title: absoluteTime(row.lastRunAt),
		},
	];
	if (row.nextAttemptAt != null) {
		details.push({
			text: `retry ${relativeTime(row.nextAttemptAt)}`,
			title: absoluteTime(row.nextAttemptAt),
		});
	}
	return details;
}

function errorOf(row: DatabaseTracker): string | null {
	if (row.lastError == null) return null;
	return row.consecutiveFailures > 1
		? `${row.lastError} (${row.consecutiveFailures} failed attempts)`
		: row.lastError;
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
	const [newTrackerId, setNewTrackerId] = createSignal<number | null>(null);
	const [loading, setLoading] = createSignal(true);
	const [busy, setBusy] = createSignal(false);
	const [error, setError] = createSignal<string | null>(null);
	const [creating, setCreating] = createSignal(false);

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

	const due = createMemo(() =>
		props.trackers.filter((row) => row.isDue && !isRunning(row.trackerId)),
	);

	const associatedIds = createMemo(
		() => new Set(props.trackers.map((row) => row.trackerId)),
	);
	const available = createMemo(() =>
		allTrackers().filter((tracker) => !associatedIds().has(tracker.id)),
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
			size="lg"
			busy={busy()}
			onClose={props.onClose}
			title="Trackers"
			subtitle={props.name}
			footer={
				<Button variant="cancel" onClick={props.onClose}>
					Close
				</Button>
			}
		>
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
					title="Importing into this database"
					action={
						<Show when={props.trackers.length > 0}>
							<Button
								size="sm"
								disabled={due().length === 0}
								title={
									due().length === 0
										? "Every tracker is up to date or already running"
										: undefined
								}
								onClick={() => run(due())}
							>
								<PlayIcon size={11} />
								Run all due{due().length > 0 ? ` (${due().length})` : ""}
							</Button>
						</Show>
					}
				>
					<Show
						when={props.trackers.length > 0}
						fallback={
							<div class="database-trackers__empty">
								<span>
									No trackers import into this database yet. Create one, or add
									an existing tracker below.
								</span>
								<Button onClick={() => setCreating(true)}>
									<NewGameIcon size={13} />
									New tracker…
								</Button>
							</div>
						}
					>
						<div class="database-trackers__list">
							<For each={props.trackers}>
								{(row) => {
									const running = () => isRunning(row.trackerId);
									return (
										<TrackerCard
											name={row.name}
											status={statusOf(row, running())}
											source={`${sourceLabel(row.provider, row.resourceType)} · ${targetText(row.resourceType, row.target)}`}
											details={detailsOf(row)}
											error={errorOf(row)}
											trailing={
												<>
													<Show
														when={running()}
														fallback={
															<IconButton
																size="sm"
																title={
																	row.isDue
																		? "Run now"
																		: "Up to date; it runs again when due"
																}
																aria-label={`Run ${row.name}`}
																disabled={!row.isDue}
																onClick={() => run([row])}
															>
																<PlayIcon size={12} />
															</IconButton>
														}
													>
														<span
															class="spinner spinner--mini database-trackers__spinner"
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
																? "Can't remove a running tracker"
																: "Stop importing into this database"
														}
														aria-label={`Remove ${row.name} from this database`}
														disabled={running()}
														onClick={() => void remove(row.trackerId)}
													>
														<DeleteIcon size={12} />
													</IconButton>
												</>
											}
										/>
									);
								}}
							</For>
						</div>
						<Show when={runningCount() > 0}>
							<span class="database-trackers__running">
								<span class="spinner spinner--mini" />
								{runningCount() === 1
									? "1 tracker running…"
									: `${runningCount()} trackers running…`}
							</span>
						</Show>
					</Show>
				</Section>

				<Section
					title="Add a tracker"
					description="Import another tracker's games into this database too."
				>
					<Show
						when={!loading()}
						fallback={
							<div class="database-trackers__loading">
								<span class="spinner spinner--mini" />
							</div>
						}
					>
						<Show
							when={available().length > 0}
							fallback={
								<p class="database-trackers__note">
									{allTrackers().length === 0
										? "You don't have any trackers yet."
										: "Every tracker already imports into this database."}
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
									ariaLabel="Tracker to add"
								/>
								<Button
									disabled={newTrackerId() == null}
									onClick={() => void associate()}
								>
									Add
								</Button>
							</div>
						</Show>
					</Show>
					<div class="database-trackers__links">
						<Button variant="ghost" size="sm" onClick={() => setCreating(true)}>
							<NewGameIcon size={13} />
							New tracker…
						</Button>
						<Button variant="ghost" size="sm" onClick={props.onOpenSettings}>
							Manage all trackers…
						</Button>
					</div>
				</Section>
			</div>

			<Show when={creating()}>
				<TrackerDialog
					tracker={null}
					initialDatabases={[props.path]}
					onClose={() => setCreating(false)}
					onSaved={() => {
						setCreating(false);
						props.onChanged();
						void load();
					}}
				/>
			</Show>
		</Modal>
	);
}
