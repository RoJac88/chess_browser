import { createEffect, createSignal, For, onCleanup, Show } from "solid-js";
import {
	type BroadcastSummary,
	extractError,
	listBroadcasts,
	listTopBroadcasts,
} from "../../commands";
import { Badge } from "../ui/Badge";
import { Button } from "../ui/Button";
import { EmptyState } from "../ui/EmptyState";
import { LoadingState } from "../ui/LoadingState";
import { Meter } from "../ui/Meter";
import { Modal } from "../ui/Modal";
import { SegmentedControl, type SegmentOption } from "../ui/SegmentedControl";
import { StatusMessage } from "../ui/StatusMessage";
import { TextInput } from "../ui/TextInput";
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
	variant: "success" | "info" | "neutral";
} {
	if (entry.active) return { label: "Live", variant: "success" };
	const now = Date.now();
	const start =
		entry.startsAt ?? [...(entry.dates ?? [])].sort((a, b) => a - b)[0] ?? null;
	if (start != null && start > now)
		return { label: "Upcoming", variant: "info" };
	return { label: "Finished", variant: "neutral" };
}

function roundsLabel(entry: BroadcastSummary): string {
	if (entry.rounds != null) {
		return `${entry.finishedRounds} of ${entry.rounds} rounds played`;
	}
	const last = entry.roundsDetail[entry.roundsDetail.length - 1];
	if (last?.name) return `Last round: ${last.name}`;
	if (entry.roundsDetail.length > 0)
		return `${entry.finishedRounds} round${entry.finishedRounds === 1 ? "" : "s"} played`;
	return "";
}

function roundsProgress(entry: BroadcastSummary): number | null {
	if (entry.rounds != null && entry.rounds > 0) {
		return Math.min(1, Math.max(0, entry.finishedRounds / entry.rounds));
	}
	return null;
}

/** "Wijk aan Zee · 120+30 · 14-player round robin". */
function factsLine(entry: BroadcastSummary): string {
	return [entry.location, entry.timeControl, entry.format]
		.filter((part): part is string => !!part)
		.join(" · ");
}

export function BroadcastPickerDialog(props: {
	initialQuery?: string;
	/** The chosen broadcast's id and display name. */
	onSelect: (id: string, name: string) => void;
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

	// Only the newest request may update the view: a slow answer for an older
	// search or page must not overwrite a newer one.
	let latestRequest = 0;

	const loadLive = async (search: string) => {
		const request = ++latestRequest;
		setLoading(true);
		setError(null);
		try {
			const trimmed = search.trim();
			const result = await listBroadcasts(trimmed === "" ? null : trimmed, 30);
			if (request === latestRequest) setEntries(result);
		} catch (e) {
			if (request !== latestRequest) return;
			setEntries([]);
			setError(extractError(e).message);
		} finally {
			if (request === latestRequest) setLoading(false);
		}
	};

	const loadPast = async (pageNumber: number) => {
		const request = ++latestRequest;
		setLoading(true);
		setError(null);
		try {
			const result = await listTopBroadcasts(pageNumber);
			if (request !== latestRequest) return;
			setPastEntries(result.past);
			setNextPage(result.nextPage);
			setPrevPage(result.previousPage);
		} catch (e) {
			if (request !== latestRequest) return;
			setPastEntries([]);
			setError(extractError(e).message);
		} finally {
			if (request === latestRequest) setLoading(false);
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

	const tabOptions: SegmentOption<PickerTab>[] = [
		{ value: "live", label: "Live & recent" },
		{ value: "past", label: "Past events" },
	];

	return (
		<Modal
			size="lg"
			onClose={props.onClose}
			title="Choose a broadcast"
			subtitle="Pick a Lichess relay event instead of pasting its URL."
			footer={
				<>
					<Button variant="cancel" onClick={props.onClose}>
						Cancel
					</Button>
					<Button
						variant="primary"
						disabled={selected() == null}
						onClick={() => {
							const entry = selected();
							if (entry) props.onSelect(entry.id, entry.name);
						}}
					>
						Select broadcast
					</Button>
				</>
			}
		>
			<div class="dialog__body broadcast-picker__body">
				<div class="broadcast-picker__toolbar">
					<SegmentedControl
						options={tabOptions}
						value={tab()}
						onChange={setTab}
						ariaLabel="Broadcast lists"
					/>
					<Show when={tab() === "live"}>
						<TextInput
							class="broadcast-picker__search"
							type="search"
							value={query()}
							onInput={(event) => setQuery(event.currentTarget.value)}
							placeholder="Search by name, e.g. Olympiad"
							aria-label="Search broadcasts"
							autocomplete="off"
							spellcheck={false}
							autofocus
						/>
					</Show>
					<Show when={loading() && visible().length > 0}>
						<span
							class="spinner spinner--mini broadcast-picker__busy"
							role="status"
							aria-label="Loading broadcasts"
						/>
					</Show>
				</div>

				<Show when={error()}>
					<StatusMessage
						variant="danger"
						title="Could not load broadcasts"
						actions={
							<Button size="sm" onClick={retry}>
								Retry
							</Button>
						}
					>
						{error()}
					</StatusMessage>
				</Show>

				<Show
					when={visible().length > 0 || !loading()}
					fallback={<LoadingState label="Loading broadcasts…" />}
				>
					<Show
						when={visible().length > 0}
						fallback={
							<Show when={!error()}>
								<EmptyState
									variant="padded"
									message={
										tab() === "live"
											? "No broadcasts match. Try a different search."
											: "No past broadcasts on this page."
									}
								/>
							</Show>
						}
					>
						{/* Keep the previous results while a new page or search
						    loads, dimmed, so the dialog doesn't jump. */}
						<div
							class="broadcast-picker__grid"
							classList={{ "broadcast-picker__grid--loading": loading() }}
						>
							<For each={visible()}>
								{(entry) => {
									const status = statusOf(entry);
									const progress = roundsProgress(entry);
									const facts = factsLine(entry);
									const rounds = roundsLabel(entry);
									const isSelected = () => selectedId() === entry.id;
									return (
										<button
											type="button"
											class="broadcast-picker__card"
											classList={{
												"broadcast-picker__card--selected": isSelected(),
											}}
											aria-pressed={isSelected()}
											title={`${entry.name} (${entry.id})`}
											onClick={() => setSelectedId(entry.id)}
											onDblClick={() => props.onSelect(entry.id, entry.name)}
										>
											<span class="broadcast-picker__card-head">
												<span class="broadcast-picker__title">
													{entry.name}
												</span>
												<Badge variant={status.variant}>{status.label}</Badge>
											</span>
											<span class="broadcast-picker__meta">
												{dateRange(entry)}
												<Show when={entry.group}>
													{" · "}
													{entry.group}
												</Show>
											</span>
											<Show when={facts}>
												<span class="broadcast-picker__meta">{facts}</span>
											</Show>
											<Show when={entry.players}>
												<span class="broadcast-picker__players">
													{entry.players}
												</span>
											</Show>
											<Show when={rounds}>
												<span class="broadcast-picker__rounds">
													<Show when={progress != null}>
														<Meter
															size="sm"
															tone={entry.active ? "success" : "accent"}
															value={Math.round((progress ?? 0) * 100)}
															label={rounds}
															class="broadcast-picker__meter"
														/>
													</Show>
													<span class="broadcast-picker__meta">{rounds}</span>
												</span>
											</Show>
										</button>
									);
								}}
							</For>
						</div>
					</Show>
				</Show>

				<Show
					when={tab() === "past" && (prevPage() != null || nextPage() != null)}
				>
					<div class="broadcast-picker__paging">
						<Button
							size="sm"
							disabled={prevPage() == null || loading()}
							onClick={() => {
								const previous = prevPage();
								if (previous != null) setPage(previous);
							}}
						>
							← Newer
						</Button>
						<span class="broadcast-picker__page">Page {page()}</span>
						<Button
							size="sm"
							disabled={nextPage() == null || loading()}
							onClick={() => {
								const next = nextPage();
								if (next != null) setPage(next);
							}}
						>
							Older →
						</Button>
					</div>
				</Show>
			</div>
		</Modal>
	);
}
