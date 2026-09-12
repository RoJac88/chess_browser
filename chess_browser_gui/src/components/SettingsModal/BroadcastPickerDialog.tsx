import { createEffect, createSignal, For, onCleanup, Show } from "solid-js";
import {
	type BroadcastSummary,
	extractError,
	listBroadcasts,
	listTopBroadcasts,
} from "../../commands";
import { Badge } from "../ui/Badge";
import { Button } from "../ui/Button";
import { DialogFooter } from "../ui/DialogFooter";
import { DialogHeader } from "../ui/DialogHeader";
import { EmptyState } from "../ui/EmptyState";
import { LabeledTextField } from "../ui/LabeledTextField";
import { LoadingState } from "../ui/LoadingState";
import { Modal } from "../ui/Modal";
import { StatusMessage } from "../ui/StatusMessage";
import "./BroadcastPickerDialog.css";

type PickerTab = "live" | "past";

function formatDate(ms: number): string {
	return new Date(ms).toLocaleDateString(undefined, {
		year: "numeric",
		month: "short",
		day: "numeric",
	});
}

function dateRange(entry: BroadcastSummary): string {
	const dates = [...(entry.dates ?? [])].sort((a, b) => a - b);
	if (dates.length >= 2) {
		return `${formatDate(dates[0])} – ${formatDate(dates[dates.length - 1])}`;
	}
	if (dates.length === 1) return formatDate(dates[0]);
	if (entry.startsAt != null) return formatDate(entry.startsAt);
	return "Date unknown";
}

function statusOf(entry: BroadcastSummary): {
	label: string;
	variant: "success" | "warning" | "neutral";
} {
	if (entry.active) return { label: "Live", variant: "success" };
	const now = Date.now();
	const start =
		entry.startsAt ?? [...(entry.dates ?? [])].sort((a, b) => a - b)[0] ?? null;
	if (start != null && start > now)
		return { label: "Upcoming", variant: "warning" };
	return { label: "Finished", variant: "neutral" };
}

function roundsLabel(entry: BroadcastSummary): string {
	if (entry.rounds != null) {
		return `Rounds ${entry.finishedRounds}/${entry.rounds}`;
	}
	const last = entry.roundsDetail[entry.roundsDetail.length - 1];
	if (last?.name) return `Last round: ${last.name}`;
	if (entry.roundsDetail.length > 0)
		return `${entry.finishedRounds} round${entry.finishedRounds === 1 ? "" : "s"} finished`;
	return "Round info unavailable";
}

function roundsProgress(entry: BroadcastSummary): number | null {
	if (entry.rounds != null && entry.rounds > 0) {
		return Math.min(1, Math.max(0, entry.finishedRounds / entry.rounds));
	}
	return null;
}

export function BroadcastPickerDialog(props: {
	initialQuery?: string;
	onSelect: (id: string) => void;
	onClose: () => void;
}) {
	const [tab, setTab] = createSignal<PickerTab>("live");
	const [query, setQuery] = createSignal(props.initialQuery ?? "");
	const [debouncedQuery, setDebouncedQuery] = createSignal(
		props.initialQuery ?? "",
	);
	const [entries, setEntries] = createSignal<BroadcastSummary[]>([]);
	const [pastEntries, setPastEntries] = createSignal<BroadcastSummary[]>([]);
	const [page, setPage] = createSignal(1);
	const [nextPage, setNextPage] = createSignal<number | null>(null);
	const [prevPage, setPrevPage] = createSignal<number | null>(null);
	const [loading, setLoading] = createSignal(true);
	const [error, setError] = createSignal<string | null>(null);
	const [selectedId, setSelectedId] = createSignal<string | null>(null);

	let debounceTimer: number | undefined;
	onCleanup(() => {
		if (debounceTimer !== undefined) window.clearTimeout(debounceTimer);
	});

	createEffect(() => {
		const value = query();
		if (debounceTimer !== undefined) window.clearTimeout(debounceTimer);
		debounceTimer = window.setTimeout(() => setDebouncedQuery(value), 300);
	});

	const loadLive = async (search: string) => {
		setLoading(true);
		setError(null);
		try {
			const trimmed = search.trim();
			const result = await listBroadcasts(trimmed === "" ? null : trimmed, 30);
			setEntries(result);
			if (result.length > 0 && selectedId() == null) {
				// Keep any pre-typed id selected when it appears in results.
			}
		} catch (e) {
			setEntries([]);
			setError(extractError(e).message);
		} finally {
			setLoading(false);
		}
	};

	const loadPast = async (pageNumber: number) => {
		setLoading(true);
		setError(null);
		try {
			const result = await listTopBroadcasts(pageNumber);
			setPastEntries(result.past);
			setPage(Number(result.currentPage));
			setNextPage(result.nextPage);
			setPrevPage(result.previousPage);
		} catch (e) {
			setPastEntries([]);
			setError(extractError(e).message);
		} finally {
			setLoading(false);
		}
	};

	createEffect(() => {
		const currentTab = tab();
		if (currentTab === "live") {
			void loadLive(debouncedQuery());
		} else {
			void loadPast(page());
		}
	});

	const visible = () => (tab() === "live" ? entries() : pastEntries());
	const selected = () =>
		visible().find((entry) => entry.id === selectedId()) ?? null;

	const retry = () => {
		if (tab() === "live") void loadLive(debouncedQuery());
		else void loadPast(page());
	};

	return (
		<Modal wide onClose={props.onClose} ariaLabel="Choose a Lichess broadcast">
			<DialogHeader
				title="Choose a broadcast"
				subtitle="Pick a Lichess relay event instead of pasting its URL."
				close={props.onClose}
			/>
			<div class="dialog__body broadcast-picker__body">
				<Show when={error()}>
					<StatusMessage variant="danger" title="Could not load broadcasts">
						{error()}{" "}
						<button
							type="button"
							class="broadcast-picker__retry"
							onClick={retry}
						>
							Retry
						</button>
					</StatusMessage>
				</Show>

				<div class="broadcast-picker__toolbar">
					<div
						class="broadcast-picker__tabs"
						role="tablist"
						aria-label="Broadcast lists"
					>
						<button
							type="button"
							role="tab"
							aria-selected={tab() === "live"}
							class={`broadcast-picker__tab${tab() === "live" ? " broadcast-picker__tab--active" : ""}`}
							onClick={() => setTab("live")}
						>
							Live &amp; recent
						</button>
						<button
							type="button"
							role="tab"
							aria-selected={tab() === "past"}
							class={`broadcast-picker__tab${tab() === "past" ? " broadcast-picker__tab--active" : ""}`}
							onClick={() => setTab("past")}
						>
							Past events
						</button>
					</div>
					<Show when={tab() === "live"}>
						<div class="broadcast-picker__search">
							<LabeledTextField
								value={query()}
								onChange={setQuery}
								placeholder="Search by name, e.g. Olympiad…"
								ariaLabel="Search broadcasts"
							/>
						</div>
					</Show>
				</div>

				<Show
					when={!loading()}
					fallback={<LoadingState label="Loading broadcasts…" />}
				>
					<Show
						when={visible().length > 0}
						fallback={
							<EmptyState
								variant="padded"
								message={
									tab() === "live"
										? "No broadcasts found. Try a different search."
										: "No past broadcasts on this page."
								}
							/>
						}
					>
						<div class="broadcast-picker__grid">
							<For each={visible()}>
								{(entry) => {
									const status = statusOf(entry);
									const progress = roundsProgress(entry);
									const isSelected = () => selectedId() === entry.id;
									return (
										<button
											type="button"
											class={`broadcast-picker__card${isSelected() ? " broadcast-picker__card--selected" : ""}`}
											aria-pressed={isSelected()}
											aria-label={`Select ${entry.name}`}
											onClick={() => setSelectedId(entry.id)}
											onDblClick={() => props.onSelect(entry.id)}
										>
											<span class="broadcast-picker__title" title={entry.name}>
												{entry.name}
											</span>
											<span class="broadcast-picker__badges">
												<Badge variant={status.variant}>{status.label}</Badge>
												<Show when={entry.group}>
													<Badge variant="neutral">{entry.group}</Badge>
												</Show>
											</span>
											<span class="broadcast-picker__meta">
												{roundsLabel(entry)}
											</span>
											<Show when={progress != null}>
												<span
													class="broadcast-picker__progress"
													role="progressbar"
													aria-valuemin={0}
													aria-valuemax={100}
													aria-valuenow={Math.round((progress ?? 0) * 100)}
												>
													<span
														class="broadcast-picker__progress-fill"
														style={{
															width: `${Math.round((progress ?? 0) * 100)}%`,
														}}
													/>
												</span>
											</Show>
											<span class="broadcast-picker__meta">
												{dateRange(entry)}
											</span>
											<span class="broadcast-picker__url" title={entry.url}>
												{entry.url.replace(
													"https://lichess.org/broadcast/",
													"",
												)}{" "}
												· {entry.id}
											</span>
										</button>
									);
								}}
							</For>
						</div>
					</Show>
				</Show>

				<Show when={tab() === "past" && !loading()}>
					<div class="broadcast-picker__paging">
						<Button
							size="sm"
							disabled={prevPage() == null}
							onClick={() => setPage((p) => Math.max(1, p - 1))}
						>
							← Newer
						</Button>
						<span class="broadcast-picker__page">Page {page()}</span>
						<Button
							size="sm"
							disabled={nextPage() == null}
							onClick={() => setPage((p) => p + 1)}
						>
							Older →
						</Button>
					</div>
				</Show>

				<Show when={selected()}>
					{(entry) => (
						<p class="broadcast-picker__selection">
							Selected: <strong>{entry().name}</strong> ({entry().id})
						</p>
					)}
				</Show>
			</div>
			<DialogFooter>
				<Button variant="cancel" onClick={props.onClose}>
					Cancel
				</Button>
				<Button
					variant="primary"
					disabled={selectedId() == null}
					onClick={() => {
						const id = selectedId();
						if (id) props.onSelect(id);
					}}
				>
					Select broadcast
				</Button>
			</DialogFooter>
		</Modal>
	);
}
