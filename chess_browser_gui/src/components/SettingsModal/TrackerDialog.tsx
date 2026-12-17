import {
	createEffect,
	createMemo,
	createSignal,
	For,
	type JSX,
	Show,
} from "solid-js";
import type { Color, JsonScalar } from "../../bindings";
import {
	associateTracker,
	createTracker,
	disassociateTracker,
	extractError,
	getTrackerCapabilities,
	type Tracker,
	type TrackerCapabilities,
	type TrackerResourceType,
	type TrackerTimeControl,
	type TrackerVariant,
	updateTracker,
} from "../../commands";
import { basename, parentPath } from "../../lib/path";
import {
	absoluteTime,
	lastRunText,
	PROVIDER_LABEL,
	sourceLabel,
	TIME_CONTROL_LABELS,
	VARIANT_LABELS,
} from "../../lib/trackerFormat";
import { loadLastOpenedDir } from "../../utils";
import { FilePickerDialog } from "../FilePickerDialog";
import { DatabaseIcon, DeleteIcon } from "../icons";
import { Badge } from "../ui/Badge";
import { Button } from "../ui/Button";
import { Disclosure } from "../ui/Disclosure";
import { FormField } from "../ui/FormField";
import { IconButton } from "../ui/IconButton";
import { Modal } from "../ui/Modal";
import { NumberInput } from "../ui/NumberInput";
import { Section } from "../ui/Section";
import { SegmentedControl, type SegmentOption } from "../ui/SegmentedControl";
import { SelectField } from "../ui/SelectField";
import { StatusMessage } from "../ui/StatusMessage";
import { UiSwitch } from "../ui/Switch";
import { TextInput } from "../ui/TextInput";
import { ToggleChips } from "../ui/ToggleChips";
import { BroadcastPickerDialog } from "./BroadcastPickerDialog";
import "./TrackerDialog.css";

/** The valid provider × resource pairs, offered as one choice. */
type TrackerSource = "lichess_player" | "lichess_broadcast" | "chesscom_player";

const SOURCE_OPTIONS: SegmentOption<TrackerSource>[] = [
	{ value: "lichess_player", label: "Lichess player" },
	{ value: "lichess_broadcast", label: "Lichess broadcast" },
	{ value: "chesscom_player", label: "Chess.com player" },
];

const SOURCE_SPEC: Record<
	TrackerSource,
	{ provider: "lichess" | "chess_com"; resource: TrackerResourceType }
> = {
	lichess_player: { provider: "lichess", resource: "player_games" },
	lichess_broadcast: { provider: "lichess", resource: "broadcast_games" },
	chesscom_player: { provider: "chess_com", resource: "player_games" },
};

/** Profile URL prefix shown inside the username field. */
const PROFILE_PREFIX: Record<"lichess" | "chess_com", string> = {
	lichess: "lichess.org/@/",
	chess_com: "chess.com/member/",
};

/** Refresh presets in hours; anything else is "custom". */
const REFRESH_PRESETS = [
	{ value: "1", label: "Every hour" },
	{ value: "6", label: "Every 6 hours" },
	{ value: "24", label: "Every day" },
	{ value: "168", label: "Every week" },
	{ value: "custom", label: "Custom…" },
] as const;
type RefreshPreset = (typeof REFRESH_PRESETS)[number]["value"];

const RATED_OPTIONS: SegmentOption<"any" | "rated" | "casual">[] = [
	{ value: "any", label: "Any" },
	{ value: "rated", label: "Rated" },
	{ value: "casual", label: "Casual" },
];

const COLOR_OPTIONS: SegmentOption<"any" | "white" | "black">[] = [
	{ value: "any", label: "Any" },
	{ value: "white", label: "White" },
	{ value: "black", label: "Black" },
];

/**
 * Friendly wording for the provider-specific options the backend reports
 * (Lichess today). Unknown keys fall back to a generic Default/Yes/No.
 */
const KNOWN_FLAGS: Record<
	string,
	| { kind: "tri"; label: string; options: [string, string, string] }
	| { kind: "switch"; label: string; hint: string }
> = {
	analysed: {
		kind: "tri",
		label: "Computer analysis",
		options: ["Any", "Analysed", "Not analysed"],
	},
	clocks: {
		kind: "switch",
		label: "Include clock times",
		hint: "Adds each move's remaining time as a comment.",
	},
	evals: {
		kind: "switch",
		label: "Include engine evaluations",
		hint: "Adds Lichess's evaluation to analysed games.",
	},
};

/** "max_rating" → "Max rating", "includeOpening" → "Include opening". */
function humanizeKey(key: string): string {
	const words = key
		.replace(/([a-z])([A-Z])/g, "$1 $2")
		.replace(/[_-]+/g, " ")
		.trim()
		.toLowerCase();
	return words.charAt(0).toUpperCase() + words.slice(1);
}

function dateToMs(value: string, endOfDay: boolean): number | null {
	if (!value) return null;
	const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(value);
	if (!match) return null;
	const ms = Date.UTC(Number(match[1]), Number(match[2]) - 1, Number(match[3]));
	return endOfDay ? ms + 86_399_000 : ms;
}

function msToDate(ms: number | null): string {
	if (ms == null) return "";
	return new Date(ms).toISOString().slice(0, 10);
}

/** One database in the tracker's list: file name, folder, status, remove. */
function DatabaseRow(props: {
	path: string;
	meta: JSX.Element;
	error?: string | null;
	onRemove: () => void;
}) {
	return (
		<li class="tracker-dialog__association">
			<DatabaseIcon size={16} class="tracker-dialog__association-icon" />
			<div class="tracker-dialog__association-text">
				<span class="tracker-dialog__association-name" title={props.path}>
					{basename(props.path)}
					<span class="tracker-dialog__association-folder">
						{parentPath(props.path)}
					</span>
				</span>
				<span class="tracker-dialog__association-meta">{props.meta}</span>
				<Show when={props.error}>
					<span class="tracker-dialog__association-error">{props.error}</span>
				</Show>
			</div>
			<IconButton
				size="sm"
				variant="danger"
				aria-label={`Remove ${basename(props.path)}`}
				title="Remove from this tracker"
				onClick={props.onRemove}
			>
				<DeleteIcon size={12} />
			</IconButton>
		</li>
	);
}

export function TrackerDialog(props: {
	tracker: Tracker | null;
	/** Databases already added when the dialog opens (new trackers). */
	initialDatabases?: string[];
	onClose: () => void;
	onSaved: () => void;
}) {
	const isEdit = props.tracker != null;
	const initialFilters = props.tracker?.spec.filters;

	const [name, setName] = createSignal(props.tracker?.name ?? "");
	const [provider, setProvider] = createSignal(
		props.tracker?.provider ?? "lichess",
	);
	const [resource, setResource] = createSignal<TrackerResourceType>(
		props.tracker?.spec.resourceType ?? "player_games",
	);
	const [username, setUsername] = createSignal(
		props.tracker?.spec.username ?? "",
	);
	const [broadcast, setBroadcast] = createSignal(
		props.tracker?.spec.broadcast ?? "",
	);
	// Display name of a broadcast chosen in the picker; dropped when the id
	// is edited by hand, since it may no longer match.
	const [broadcastName, setBroadcastName] = createSignal<string | null>(null);

	const source = (): TrackerSource =>
		resource() === "broadcast_games"
			? "lichess_broadcast"
			: provider() === "chess_com"
				? "chesscom_player"
				: "lichess_player";

	/** Name used when the Name field is left empty. */
	const defaultName = () => {
		if (resource() === "broadcast_games") {
			const id = broadcast().trim();
			return broadcastName() ?? (id ? `Broadcast ${id}` : "");
		}
		const user = username().trim();
		return user ? `${user} · ${PROVIDER_LABEL[provider()]}` : "";
	};

	const [since, setSince] = createSignal(
		msToDate(initialFilters?.since ?? null),
	);
	const [until, setUntil] = createSignal(
		msToDate(initialFilters?.until ?? null),
	);
	const [maxGames, setMaxGames] = createSignal(
		initialFilters?.max != null ? String(initialFilters.max) : "",
	);
	const [timeControls, setTimeControls] = createSignal(
		new Set(initialFilters?.timeControls ?? []),
	);
	const [variants, setVariants] = createSignal(
		new Set(initialFilters?.variants ?? []),
	);
	const [rated, setRated] = createSignal<"any" | "rated" | "casual">(
		initialFilters?.rated === true
			? "rated"
			: initialFilters?.rated === false
				? "casual"
				: "any",
	);
	const [color, setColor] = createSignal<"any" | "white" | "black">(
		initialFilters?.color ?? "any",
	);
	const [opponent, setOpponent] = createSignal(initialFilters?.opponent ?? "");
	const [extras, setExtras] = createSignal<Map<string, JsonScalar>>(
		new Map(Object.entries(initialFilters?.extra ?? {})),
	);

	const [staleHours, setStaleHours] = createSignal(
		String(
			props.tracker != null
				? Math.max(1, Math.round(props.tracker.staleAfterSecs / 3600))
				: 24,
		),
	);
	const [refreshPreset, setRefreshPreset] = createSignal<RefreshPreset>(
		REFRESH_PRESETS.find((preset) => preset.value === staleHours())?.value ??
			"custom",
	);

	const initialAssociations = props.tracker?.associations ?? [];
	const [addedPaths, setAddedPaths] = createSignal<string[]>(
		props.initialDatabases ?? [],
	);
	const [removedPaths, setRemovedPaths] = createSignal<string[]>([]);
	const [pickerOpen, setPickerOpen] = createSignal(false);
	const [broadcastPickerOpen, setBroadcastPickerOpen] = createSignal(false);

	const [capabilities, setCapabilities] =
		createSignal<TrackerCapabilities | null>(null);
	const [saving, setSaving] = createSignal(false);
	const [error, setError] = createSignal<string | null>(null);
	// Field errors appear only after a save attempt, not while typing.
	const [attempted, setAttempted] = createSignal(false);
	let heroInput: HTMLInputElement | undefined;
	const heroError = () => {
		if (!attempted()) return undefined;
		if (resource() === "player_games" && !username().trim())
			return "Enter the player's username.";
		if (resource() === "broadcast_games" && !broadcast().trim())
			return "Enter a broadcast id or URL, or browse for one.";
		return undefined;
	};
	// Set once the tracker exists. If attaching a database then fails, a retry
	// updates this tracker instead of creating a duplicate.
	const [savedId, setSavedId] = createSignal<number | null>(
		props.tracker?.id ?? null,
	);
	const attached = new Set<string>();
	const detached = new Set<string>();

	// Ignore a slow answer for a source the user has already switched away from.
	let capabilitiesRequest = 0;
	createEffect(() => {
		const p = provider();
		const r = resource();
		const request = ++capabilitiesRequest;
		void getTrackerCapabilities(p, r)
			.then((caps) => {
				if (request === capabilitiesRequest) setCapabilities(caps);
			})
			.catch(() => {
				if (request === capabilitiesRequest) setCapabilities(null);
			});
	});

	/** Closing after a partly failed create still refreshes the list. */
	const close = () => {
		if (!isEdit && savedId() != null) props.onSaved();
		else props.onClose();
	};

	const stagedAssociations = createMemo(() => {
		const removed = new Set(removedPaths());
		const existing = initialAssociations.filter(
			(association) => !removed.has(association.databasePath),
		);
		const added = addedPaths().filter(
			(path) =>
				!existing.some((association) => association.databasePath === path),
		);
		return { existing, added };
	});

	const hasDatabases = () =>
		stagedAssociations().existing.length > 0 ||
		stagedAssociations().added.length > 0;

	const resetCapabilityFilters = () => {
		setTimeControls(new Set<TrackerTimeControl>());
		setVariants(new Set<TrackerVariant>());
		setExtras(new Map<string, JsonScalar>());
		setRated("any");
		setColor("any");
		setOpponent("");
	};

	const changeSource = (next: TrackerSource) => {
		if (next === source()) return;
		setProvider(SOURCE_SPEC[next].provider);
		setResource(SOURCE_SPEC[next].resource);
		resetCapabilityFilters();
	};

	const toggleTimeControl = (value: TrackerTimeControl, checked: boolean) => {
		setTimeControls((prev) => {
			const next = new Set(prev);
			if (checked) next.add(value);
			else next.delete(value);
			return next;
		});
	};

	const toggleVariant = (value: TrackerVariant, checked: boolean) => {
		setVariants((prev) => {
			const next = new Set(prev);
			if (checked) next.add(value);
			else next.delete(value);
			return next;
		});
	};

	const setExtra = (key: string, value: JsonScalar | undefined) => {
		setExtras((prev) => {
			const next = new Map(prev);
			if (value === undefined) next.delete(key);
			else next.set(key, value);
			return next;
		});
	};

	const flagExtras = () =>
		(capabilities()?.extra ?? []).filter((option) => option.kind === "flag");
	const numberExtras = () =>
		(capabilities()?.extra ?? []).filter((option) => option.kind === "number");
	const textExtras = () =>
		(capabilities()?.extra ?? []).filter((option) => option.kind === "text");

	const addPath = (path: string) => {
		setPickerOpen(false);
		if (initialAssociations.some((a) => a.databasePath === path)) {
			setRemovedPaths((prev) => prev.filter((p) => p !== path));
		} else {
			setAddedPaths((prev) => (prev.includes(path) ? prev : [...prev, path]));
		}
	};

	const removePath = (path: string) => {
		setAddedPaths((prev) => prev.filter((p) => p !== path));
		if (initialAssociations.some((a) => a.databasePath === path)) {
			setRemovedPaths((prev) => (prev.includes(path) ? prev : [...prev, path]));
		}
	};

	const save = async () => {
		setError(null);
		setAttempted(true);
		if (heroError()) {
			heroInput?.focus();
			return;
		}
		const hours = refreshPreset() === "custom" ? staleHours() : refreshPreset();
		const staleAfterSecs = Math.max(1, Math.round(Number(hours) || 24)) * 3600;
		const input = {
			name: name().trim() || defaultName(),
			provider: provider(),
			spec: {
				resourceType: resource(),
				username: resource() === "player_games" ? username().trim() : null,
				broadcast: resource() === "broadcast_games" ? broadcast().trim() : null,
				filters: {
					since: dateToMs(since(), false),
					until: dateToMs(until(), true),
					max: maxGames().trim() === "" ? null : Number(maxGames()),
					timeControls: [...timeControls()],
					variants: [...variants()],
					rated: rated() === "any" ? null : rated() === "rated",
					color: color() === "any" ? null : (color() as Color),
					opponent: opponent().trim() === "" ? null : opponent().trim(),
					extra: Object.fromEntries(extras()) as Record<string, JsonScalar>,
				},
			},
			staleAfterSecs,
		};

		setSaving(true);
		try {
			const existingId = savedId();
			const saved =
				existingId != null
					? await updateTracker(existingId, input)
					: await createTracker(input);
			setSavedId(saved.id);
			for (const path of addedPaths()) {
				if (attached.has(path)) continue;
				await associateTracker(saved.id, path);
				attached.add(path);
			}
			for (const path of removedPaths()) {
				if (detached.has(path)) continue;
				await disassociateTracker(saved.id, path);
				detached.add(path);
			}
			props.onSaved();
		} catch (e) {
			const message = extractError(e).message;
			setError(
				!isEdit && savedId() != null
					? `The tracker was created, but a database could not be attached: ${message}`
					: message,
			);
		} finally {
			setSaving(false);
		}
	};

	return (
		<Modal
			size="lg"
			busy={saving()}
			onClose={close}
			title={isEdit ? "Edit tracker" : "New tracker"}
			subtitle={
				isEdit
					? `${sourceLabel(provider(), resource())} · the source can't be changed`
					: "Import new games from a player or broadcast automatically."
			}
			footer={
				<>
					<Button variant="cancel" onClick={close} disabled={saving()}>
						Cancel
					</Button>
					<Button
						variant="primary"
						onClick={() => void save()}
						disabled={saving()}
					>
						{isEdit ? "Save" : "Create tracker"}
					</Button>
				</>
			}
		>
			<div class="dialog__body tracker-dialog__body">
				<Show when={error()}>
					<StatusMessage
						variant="danger"
						title="Could not save tracker"
						onDismiss={() => setError(null)}
					>
						{error()}
					</StatusMessage>
				</Show>

				<div class="tracker-dialog__source">
					<Show when={!isEdit}>
						<FormField label="Source">
							<SegmentedControl
								options={SOURCE_OPTIONS}
								value={source()}
								onChange={changeSource}
								stretch
							/>
						</FormField>
					</Show>

					<Show
						when={resource() === "player_games"}
						fallback={
							<FormField
								label="Broadcast"
								hint="A Lichess broadcast id (8 characters) or its URL."
								error={heroError()}
								action={
									<Button
										size="lg"
										onClick={() => setBroadcastPickerOpen(true)}
									>
										Browse…
									</Button>
								}
							>
								<TextInput
									size="lg"
									ref={(el) => {
										heroInput = el;
									}}
									value={broadcast()}
									onInput={(event) => {
										setBroadcast(event.currentTarget.value);
										setBroadcastName(null);
									}}
									placeholder="AbCd1234 or lichess.org/broadcast/…"
									autofocus={!isEdit}
								/>
							</FormField>
						}
					>
						<FormField label="Player username" error={heroError()}>
							<TextInput
								size="lg"
								ref={(el) => {
									heroInput = el;
								}}
								leading={PROFILE_PREFIX[provider()]}
								value={username()}
								onInput={(event) => setUsername(event.currentTarget.value)}
								placeholder="DrNykterstein"
								autocomplete="off"
								spellcheck={false}
								autofocus={!isEdit}
							/>
						</FormField>
					</Show>

					<div class="tracker-dialog__meta">
						<FormField
							label="Name"
							hint="Optional. Shown in the trackers list."
						>
							<TextInput
								value={name()}
								onInput={(event) => setName(event.currentTarget.value)}
								placeholder={
									defaultName() ||
									(resource() === "broadcast_games"
										? "Defaults to the broadcast name"
										: "Defaults to the player's name")
								}
							/>
						</FormField>
						<FormField
							label="Refresh"
							action={
								<Show when={refreshPreset() === "custom"}>
									<NumberInput
										defaultValue={staleHours()}
										value={staleHours()}
										min={1}
										max={8760}
										onInput={setStaleHours}
										ariaLabel="Refresh interval in hours"
									/>
									<span class="tracker-dialog__unit">hours</span>
								</Show>
							}
						>
							<SelectField<RefreshPreset>
								options={REFRESH_PRESETS.map((preset) => preset.value)}
								optionValue={(value) => value}
								optionLabel={(value) =>
									REFRESH_PRESETS.find((preset) => preset.value === value)
										?.label ?? value
								}
								value={refreshPreset()}
								onChange={(value) => {
									if (value) setRefreshPreset(value);
								}}
							/>
						</FormField>
					</div>
				</div>

				<Section
					title="Databases"
					description="New games are imported into these databases."
					action={
						<Show when={hasDatabases()}>
							<Button size="sm" onClick={() => setPickerOpen(true)}>
								<DatabaseIcon size={13} />
								Add database…
							</Button>
						</Show>
					}
				>
					<Show
						when={hasDatabases()}
						fallback={
							<div class="tracker-dialog__empty">
								<span>
									Add a database to start importing games. Until then the
									tracker won't run.
								</span>
								<Button onClick={() => setPickerOpen(true)}>
									<DatabaseIcon size={13} />
									Add database…
								</Button>
							</div>
						}
					>
						<ul class="tracker-dialog__associations">
							<For each={stagedAssociations().existing}>
								{(association) => (
									<DatabaseRow
										path={association.databasePath}
										onRemove={() => removePath(association.databasePath)}
										meta={
											<>
												<span>
													{association.gamesImportedTotal.toLocaleString()}{" "}
													imported
												</span>
												<span title={absoluteTime(association.lastRunAt)}>
													{lastRunText(association.lastRunAt)}
												</span>
											</>
										}
										error={association.lastError}
									/>
								)}
							</For>
							<For each={stagedAssociations().added}>
								{(path) => (
									<DatabaseRow
										path={path}
										onRemove={() => removePath(path)}
										meta={<Badge variant="info">Added on save</Badge>}
									/>
								)}
							</For>
						</ul>
					</Show>
				</Section>

				<Section
					title="Filters"
					description="Leave empty to include everything."
				>
					<div class="tracker-dialog__filters">
						<Show
							when={
								capabilities()?.supportsRated || capabilities()?.playerScoped
							}
						>
							<div class="tracker-dialog__filter-row">
								<Show when={capabilities()?.supportsRated}>
									<FormField label="Rated">
										<SegmentedControl
											options={RATED_OPTIONS}
											value={rated()}
											onChange={setRated}
										/>
									</FormField>
								</Show>
								<Show when={capabilities()?.playerScoped}>
									<FormField label="Color">
										<SegmentedControl
											options={COLOR_OPTIONS}
											value={color()}
											onChange={setColor}
										/>
									</FormField>
									<FormField label="Opponent" class="tracker-dialog__opponent">
										<TextInput
											value={opponent()}
											onInput={(event) =>
												setOpponent(event.currentTarget.value)
											}
											placeholder="Any opponent"
											autocomplete="off"
											spellcheck={false}
										/>
									</FormField>
								</Show>
							</div>
						</Show>

						<Show when={(capabilities()?.timeControls.length ?? 0) > 0}>
							<FormField label="Time controls">
								<ToggleChips
									options={(capabilities()?.timeControls ?? []).map(
										(value) => ({ value, label: TIME_CONTROL_LABELS[value] }),
									)}
									selected={timeControls()}
									onToggle={toggleTimeControl}
								/>
							</FormField>
						</Show>

						<Show when={(capabilities()?.variants.length ?? 0) > 0}>
							<FormField label="Variants">
								<ToggleChips
									options={(capabilities()?.variants ?? []).map((value) => ({
										value,
										label: VARIANT_LABELS[value],
									}))}
									selected={variants()}
									onToggle={toggleVariant}
								/>
							</FormField>
						</Show>
					</div>

					<Disclosure label="Advanced" class="tracker-dialog__advanced">
						<div class="tracker-dialog__advanced-body">
							<div class="tracker-dialog__row">
								<FormField label="Since">
									<TextInput
										type="date"
										value={since()}
										onInput={(event) => setSince(event.currentTarget.value)}
									/>
								</FormField>
								<FormField label="Until">
									<TextInput
										type="date"
										value={until()}
										onInput={(event) => setUntil(event.currentTarget.value)}
									/>
								</FormField>
								<FormField
									label="Max games per run"
									hint="Leave empty for the default."
								>
									<NumberInput
										class="tracker-dialog__max"
										defaultValue={maxGames()}
										value={maxGames()}
										min={1}
										onInput={setMaxGames}
										placeholder="10000"
									/>
								</FormField>
							</div>

							<For each={flagExtras()}>
								{(option) => {
									const value = () => extras().get(option.key);
									const known = KNOWN_FLAGS[option.key];
									if (known?.kind === "switch") {
										return (
											<div class="tracker-dialog__switch">
												<UiSwitch
													label={known.label}
													checked={value() !== false}
													onChange={(on) =>
														setExtra(option.key, on ? undefined : false)
													}
												/>
												<span class="tracker-dialog__switch-hint">
													{known.hint}
												</span>
											</div>
										);
									}
									const labels =
										known?.kind === "tri"
											? known.options
											: ["Default", "Yes", "No"];
									return (
										<FormField
											label={known?.label ?? humanizeKey(option.key)}
											hint={known ? undefined : option.description}
										>
											<SegmentedControl
												options={[
													{ value: "default", label: labels[0] },
													{ value: "yes", label: labels[1] },
													{ value: "no", label: labels[2] },
												]}
												value={
													value() === true
														? "yes"
														: value() === false
															? "no"
															: "default"
												}
												onChange={(v) =>
													setExtra(
														option.key,
														v === "yes" ? true : v === "no" ? false : undefined,
													)
												}
											/>
										</FormField>
									);
								}}
							</For>

							<For each={numberExtras()}>
								{(option) => {
									const value = () => extras().get(option.key);
									return (
										<FormField
											label={humanizeKey(option.key)}
											hint={option.description}
										>
											<NumberInput
												defaultValue={
													typeof value() === "number" ? String(value()) : ""
												}
												value={
													typeof value() === "number" ? String(value()) : ""
												}
												onInput={(v) =>
													setExtra(
														option.key,
														v.trim() === "" ? undefined : Number(v),
													)
												}
											/>
										</FormField>
									);
								}}
							</For>

							<For each={textExtras()}>
								{(option) => {
									const text = () => {
										const value = extras().get(option.key);
										return typeof value === "string" ? value : "";
									};
									return (
										<FormField
											label={humanizeKey(option.key)}
											hint={option.description}
										>
											<TextInput
												value={text()}
												onInput={(event) => {
													const v = event.currentTarget.value;
													setExtra(option.key, v.trim() === "" ? undefined : v);
												}}
											/>
										</FormField>
									);
								}}
							</For>
						</div>
					</Disclosure>
				</Section>
			</div>

			<Show when={pickerOpen()}>
				<FilePickerDialog
					mode="database"
					initialPath={null}
					fallbackPath={loadLastOpenedDir()}
					onSelect={addPath}
					onClose={() => setPickerOpen(false)}
				/>
			</Show>

			<Show when={broadcastPickerOpen()}>
				<BroadcastPickerDialog
					initialQuery={name()}
					onSelect={(id, broadcastTitle) => {
						setBroadcast(id);
						setBroadcastName(broadcastTitle);
						setBroadcastPickerOpen(false);
					}}
					onClose={() => setBroadcastPickerOpen(false)}
				/>
			</Show>
		</Modal>
	);
}
