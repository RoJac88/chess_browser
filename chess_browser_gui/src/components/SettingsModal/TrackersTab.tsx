import { createSignal, For, onMount, Show } from "solid-js";
import {
	deleteTracker,
	listTrackers,
	type Tracker,
	type TrackerAssociation,
	type TrackerFilters,
	type TrackerProvider,
} from "../../commands";
import { showSuccess } from "../../notify";
import { DeleteIcon, EditIcon, NewGameIcon } from "../icons";
import { Button } from "../ui/Button";
import { ConfirmDialog } from "../ui/ConfirmDialog";
import { EmptyState } from "../ui/EmptyState";
import { IconButton } from "../ui/IconButton";
import { Section } from "../ui/Section";
import type { TrackerCardStat } from "../ui/TrackerCard/TrackerCard";
import { TrackerCard } from "../ui/TrackerCard/TrackerCard";
import { TrackerDialog } from "./TrackerDialog";
import "./TrackersTab.css";

function providerLabel(provider: TrackerProvider): string {
	return provider === "lichess" ? "Lichess" : "Chess.com";
}

function resourceLabel(tracker: Tracker): string {
	return tracker.spec.resourceType === "broadcast_games"
		? "Broadcast"
		: "Player games";
}

function targetLabel(tracker: Tracker): string {
	if (tracker.spec.resourceType === "broadcast_games") {
		return tracker.spec.broadcast ?? "(no broadcast)";
	}
	return `@${tracker.spec.username ?? ""}`;
}

function filterSummary(filters: TrackerFilters): string {
	const parts: string[] = [];
	if (filters.timeControls.length > 0)
		parts.push(filters.timeControls.join(", "));
	if (filters.variants.length > 0) parts.push(filters.variants.join(", "));
	if (filters.rated === true) parts.push("rated");
	if (filters.rated === false) parts.push("casual");
	if (filters.color) parts.push(filters.color);
	if (filters.opponent) parts.push(`vs ${filters.opponent}`);
	if (filters.since != null)
		parts.push(`since ${new Date(filters.since).toISOString().slice(0, 10)}`);
	if (filters.until != null)
		parts.push(`until ${new Date(filters.until).toISOString().slice(0, 10)}`);
	if (filters.max != null) parts.push(`max ${filters.max}`);
	if (parts.length === 0) return "no filters";
	return parts.join(" · ");
}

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

function formatTimestamp(seconds: number | null): string {
	if (seconds == null) return "never";
	return new Date(seconds * 1000).toLocaleString();
}

function statsOf(tracker: Tracker): TrackerCardStat[] {
	const stats: TrackerCardStat[] = [
		{
			label: "Databases",
			value: String(tracker.associations.length),
		},
		{
			label: "Last run",
			value: formatTimestamp(latestRun(tracker.associations)),
		},
	];
	return stats;
}

function filterStats(tracker: Tracker): TrackerCardStat[] {
	const filters = tracker.spec.filters;
	const values = filterSummary(filters);
	if (values === "no filters") return [];
	return [{ label: "Filters", value: values, title: values }];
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
			setDeleteError(
				e instanceof Error ? e.message : "Could not delete tracker",
			);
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
								const hasError = () =>
									tracker.associations.some(
										(association) => association.lastError != null,
									);
								return (
									<TrackerCard
										name={tracker.name}
										providerLabel={providerLabel(tracker.provider)}
										resourceLabel={resourceLabel(tracker)}
										status={
											hasError()
												? { variant: "danger", label: "Error" }
												: tracker.associations.length === 0
													? { variant: "warning", label: "No database" }
													: { variant: "neutral", label: "Configured" }
										}
										badges={(() => {
											const badges: {
												label: string;
												variant: "danger" | "warning";
											}[] = [];
											if (hasError())
												badges.push({ label: "error", variant: "danger" });
											if (tracker.associations.length === 0) {
												badges.push({
													label: "no database",
													variant: "warning",
												});
											}
											return badges;
										})()}
										target={targetLabel(tracker)}
										stats={[...filterStats(tracker), ...statsOf(tracker)]}
										onClick={() => setDialog({ mode: "edit", tracker })}
										chevron
										trailing={
											<>
												<IconButton
													size="sm"
													aria-label={`Edit ${tracker.name}`}
													title="Edit"
													onClick={(event) => {
														event.stopPropagation();
														setDialog({ mode: "edit", tracker });
													}}
												>
													<EditIcon size={13} />
												</IconButton>
												<IconButton
													size="sm"
													variant="danger"
													aria-label={`Delete ${tracker.name}`}
													title="Delete"
													onClick={(event) => {
														event.stopPropagation();
														setDeleteTarget(tracker);
													}}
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
