import { createSignal, For, onMount, Show } from "solid-js";
import {
	deleteTracker,
	extractError,
	listTrackers,
	type Tracker,
	type TrackerAssociation,
} from "../../commands";
import { basename } from "../../lib/path";
import {
	absoluteTime,
	filterSummary,
	lastRunText,
	refreshLabel,
	sourceLabel,
	targetText,
} from "../../lib/trackerFormat";
import { showSuccess } from "../../notify";
import { DeleteIcon, EditIcon, NewGameIcon } from "../icons";
import { Button } from "../ui/Button";
import { ConfirmDialog } from "../ui/ConfirmDialog";
import { EmptyState } from "../ui/EmptyState";
import { IconButton } from "../ui/IconButton";
import { Section } from "../ui/Section";
import {
	TrackerCard,
	type TrackerCardDetail,
	type TrackerCardStatus,
} from "../ui/TrackerCard/TrackerCard";
import { TrackerDialog } from "./TrackerDialog";
import "./TrackersTab.css";

function latestRun(associations: TrackerAssociation[]): number | null {
	let latest: number | null = null;
	for (const association of associations) {
		if (
			association.lastRunAt != null &&
			(latest == null || association.lastRunAt > latest)
		) {
			latest = association.lastRunAt;
		}
	}
	return latest;
}

function cardStatus(tracker: Tracker): TrackerCardStatus | undefined {
	if (tracker.associations.some((a) => a.lastError != null))
		return { variant: "danger", label: "Error" };
	if (tracker.associations.length === 0)
		return { variant: "warning", label: "No database" };
	return undefined;
}

function cardDetails(tracker: Tracker): TrackerCardDetail[] {
	const names = tracker.associations.map((a) => basename(a.databasePath));
	const details: TrackerCardDetail[] = [];
	if (names.length > 0) {
		details.push({
			text: names.length <= 2 ? names.join(", ") : `${names.length} databases`,
			title: tracker.associations.map((a) => a.databasePath).join("\n"),
		});
	}
	details.push({ text: `refreshes ${refreshLabel(tracker.staleAfterSecs)}` });
	const last = latestRun(tracker.associations);
	details.push({
		text: lastRunText(last),
		title: absoluteTime(last),
	});
	return details;
}

/** The first failing database's error, prefixed with its name when the
 * tracker feeds more than one database. */
function cardError(tracker: Tracker): string | null {
	const failing = tracker.associations.find((a) => a.lastError != null);
	if (!failing?.lastError) return null;
	return tracker.associations.length > 1
		? `${basename(failing.databasePath)}: ${failing.lastError}`
		: failing.lastError;
}

interface TrackerDialogState {
	mode: "add" | "edit";
	tracker?: Tracker;
}

export function TrackersTab() {
	const [trackers, setTrackers] = createSignal<Tracker[]>([]);
	const [loading, setLoading] = createSignal(true);
	const [dialog, setDialog] = createSignal<TrackerDialogState | null>(null);
	const [deleteTarget, setDeleteTarget] = createSignal<Tracker | null>(null);
	const [deleting, setDeleting] = createSignal(false);
	const [deleteError, setDeleteError] = createSignal<string | null>(null);

	const refresh = async () => {
		try {
			setTrackers(await listTrackers());
		} catch {
			// listTrackers already toasted; keep the previous list.
		} finally {
			setLoading(false);
		}
	};

	onMount(() => {
		void refresh();
	});

	const confirmDelete = async () => {
		const target = deleteTarget();
		if (!target) return;
		setDeleting(true);
		setDeleteError(null);
		try {
			await deleteTracker(target.id);
			setDeleteTarget(null);
			setTrackers((prev) => prev.filter((tracker) => tracker.id !== target.id));
			showSuccess("Tracker deleted", `'${target.name}' was removed`);
		} catch (e) {
			setDeleteError(extractError(e).message);
		} finally {
			setDeleting(false);
		}
	};

	return (
		<div class="settings-trackers">
			<Section
				title="Trackers"
				description="Follow external Lichess or Chess.com sources and import new games into your databases."
			>
				<div class="settings-trackers__toolbar">
					<Button
						variant="primary"
						size="sm"
						onClick={() => setDialog({ mode: "add" })}
					>
						<NewGameIcon size={13} />
						New tracker
					</Button>
				</div>

				<Show when={loading()}>
					<div class="settings-trackers__loading">
						<div class="spinner" />
					</div>
				</Show>

				<Show when={!loading() && trackers().length === 0}>
					<EmptyState
						variant="padded"
						message={
							<>
								<p>No trackers yet.</p>
								<p class="settings-trackers__hint">
									Create one to keep a database topped up with new games.
								</p>
							</>
						}
					/>
				</Show>

				<Show when={!loading() && trackers().length > 0}>
					<div class="settings-trackers__list">
						<For each={trackers()}>
							{(tracker) => {
								return (
									<TrackerCard
										name={tracker.name}
										status={cardStatus(tracker)}
										source={`${sourceLabel(tracker.provider, tracker.spec.resourceType)} · ${targetText(
											tracker.spec.resourceType,
											tracker.spec.resourceType === "broadcast_games"
												? tracker.spec.broadcast
												: tracker.spec.username,
										)}`}
										details={cardDetails(tracker)}
										filters={filterSummary(tracker.spec.filters)}
										error={cardError(tracker)}
										onClick={() => setDialog({ mode: "edit", tracker })}
										trailing={
											<>
												<IconButton
													size="sm"
													aria-label={`Edit ${tracker.name}`}
													title="Edit"
													onClick={() => setDialog({ mode: "edit", tracker })}
												>
													<EditIcon size={13} />
												</IconButton>
												<IconButton
													size="sm"
													variant="danger"
													aria-label={`Delete ${tracker.name}`}
													title="Delete"
													onClick={() => setDeleteTarget(tracker)}
												>
													<DeleteIcon size={13} />
												</IconButton>
											</>
										}
									/>
								);
							}}
						</For>
					</div>
				</Show>
			</Section>

			<Show when={dialog()}>
				{(state) => (
					<TrackerDialog
						tracker={state().mode === "edit" ? (state().tracker ?? null) : null}
						onClose={() => setDialog(null)}
						onSaved={() => {
							setDialog(null);
							void refresh();
						}}
					/>
				)}
			</Show>

			<Show when={deleteTarget()}>
				{(target) => (
					<ConfirmDialog
						title="Delete tracker"
						message={
							<>
								Delete <strong>{target().name}</strong>? Games already imported
								are kept; only the tracker and its database associations are
								removed.
							</>
						}
						confirmLabel="Delete"
						danger
						busy={deleting()}
						error={deleteError()}
						onConfirm={() => void confirmDelete()}
						onCancel={() => {
							setDeleteTarget(null);
							setDeleteError(null);
						}}
					/>
				)}
			</Show>
		</div>
	);
}
