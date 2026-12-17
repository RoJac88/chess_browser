import { createEffect, createMemo, createSignal, For, Show } from "solid-js";
import type { Color, JsonScalar } from "../../bindings";
import {
	associateTracker,
	createTracker,
	disassociateTracker,
	extractError,
	getTrackerCapabilities,
	type Tracker,
	type TrackerAssociation,
	type TrackerCapabilities,
	type TrackerResourceType,
	type TrackerTimeControl,
	type TrackerVariant,
	updateTracker,
} from "../../commands";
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

const PROVIDER_LABEL: Record<"lichess" | "chess_com", string> = {
	lichess: "Lichess",
	chess_com: "Chess.com",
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

const TIME_CONTROL_LABELS: Record<TrackerTimeControl, string> = {
	ultra_bullet: "UltraBullet",
	bullet: "Bullet",
	blitz: "Blitz",
	rapid: "Rapid",
	classical: "Classical",
	correspondence: "Correspondence",
};

const VARIANT_LABELS: Record<TrackerVariant, string> = {
	standard: "Standard",
	chess960: "Chess960",
	crazyhouse: "Crazyhouse",
	antichess: "Antichess",
	atomic: "Atomic",
	horde: "Horde",
	king_of_the_hill: "King of the Hill",
	racing_kings: "Racing Kings",
	three_check: "Three-check",
};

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

function associationMeta(association: TrackerAssociation): string {
	const parts: string[] = [`${association.gamesImportedTotal} imported`];
	if (association.lastError) parts.push("error");
	else if (association.nextAttemptAt != null) parts.push("retry scheduled");
	return parts.join(" · ");
}

export function TrackerDialog(props: {
	tracker: Tracker | null;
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
	const [addedPaths, setAddedPaths] = createSignal<string[]>([]);
	const [removedPaths, setRemovedPaths] = createSignal<string[]>([]);
	const [pickerOpen, setPickerOpen] = createSignal(false);
	const [broadcastPickerOpen, setBroadcastPickerOpen] = createSignal(false);

	const [capabilities, setCapabilities] =
		createSignal<TrackerCapabilities | null>(null);
	const [saving, setSaving] = createSignal(false);
	const [error, setError] = createSignal<string | null>(null);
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
		if (resource() === "player_games" && !username().trim()) {
			setError("A player username is required.");
			return;
		}
		if (resource() === "broadcast_games" && !broadcast().trim()) {
			setError("A broadcast id or URL is required.");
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
					? "The source cannot be changed after creation."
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
					<FormField label="Source">
						<SegmentedControl
							options={SOURCE_OPTIONS}
							value={source()}
							onChange={changeSource}
							disabled={isEdit}
							stretch
						/>
					</FormField>

					<Show
						when={resource() === "player_games"}
						fallback={
							<FormField
								label="Broadcast"
								hint="A Lichess broadcast id (8 characters) or its URL."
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
									value={broadcast()}
									onInput={(event) => {
										setBroadcast(event.currentTarget.value);
										setBroadcastName(null);
									}}
									placeholder="AbCd1234 or lichess.org/broadcast/…"
									autofocus
								/>
							</FormField>
						}
					>
						<FormField label="Player username">
							<TextInput
								size="lg"
								leading={PROFILE_PREFIX[provider()]}
								value={username()}
								onInput={(event) => setUsername(event.currentTarget.value)}
								placeholder="DrNykterstein"
								autocomplete="off"
								spellcheck={false}
								autofocus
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
											size="sm"
											options={RATED_OPTIONS}
											value={rated()}
											onChange={setRated}
										/>
									</FormField>
								</Show>
								<Show when={capabilities()?.playerScoped}>
									<FormField label="Color">
										<SegmentedControl
											size="sm"
											options={COLOR_OPTIONS}
											value={color()}
											onChange={setColor}
										/>
									</FormField>
									<FormField label="Opponent" class="tracker-dialog__opponent">
										<TextInput
											size="sm"
											value={opponent()}
											onInput={(event) =>
												setOpponent(event.currentTarget.value)
											}
											placeholder="Any opponent"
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
								return (
									<FormField label={option.key} hint={option.description}>
										<SegmentedControl
											size="sm"
											options={[
												{ value: "default", label: "Default" },
												{ value: "yes", label: "Yes" },
												{ value: "no", label: "No" },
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
									<FormField label={option.key} hint={option.description}>
										<NumberInput
											defaultValue={
												typeof value() === "number" ? String(value()) : ""
											}
											value={typeof value() === "number" ? String(value()) : ""}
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
									<FormField label={option.key} hint={option.description}>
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
					</Disclosure>
				</Section>

				<Section
					title="Databases"
					description="New games are imported into these databases."
					action={
						<Show
							when={
								stagedAssociations().existing.length > 0 ||
								stagedAssociations().added.length > 0
							}
						>
							<Button size="sm" onClick={() => setPickerOpen(true)}>
								<DatabaseIcon size={13} />
								Add database…
							</Button>
						</Show>
					}
				>
					<Show
						when={
							stagedAssociations().existing.length > 0 ||
							stagedAssociations().added.length > 0
						}
						fallback={
							<div class="tracker-dialog__empty">
								<span>Add a database to start importing games.</span>
								<Button onClick={() => setPickerOpen(true)}>
									<DatabaseIcon size={13} />
									Add database…
								</Button>
							</div>
						}
					>
						<div class="tracker-dialog__associations">
							<For each={stagedAssociations().existing}>
								{(association) => (
									<div class="tracker-dialog__association">
										<div class="tracker-dialog__association-text">
											<span
												class="tracker-dialog__association-path"
												title={association.databasePath}
											>
												{association.databasePath}
											</span>
											<span class="tracker-dialog__association-meta">
												{associationMeta(association)}
											</span>
										</div>
										<IconButton
											size="sm"
											variant="danger"
											aria-label={`Remove ${association.databasePath}`}
											title="Remove"
											onClick={() => removePath(association.databasePath)}
										>
											<DeleteIcon size={12} />
										</IconButton>
									</div>
								)}
							</For>
							<For each={stagedAssociations().added}>
								{(path) => (
									<div class="tracker-dialog__association">
										<div class="tracker-dialog__association-text">
											<span
												class="tracker-dialog__association-path"
												title={path}
											>
												{path}
											</span>
											<span class="tracker-dialog__association-meta">
												<Badge variant="success">new</Badge>
											</span>
										</div>
										<IconButton
											size="sm"
											variant="danger"
											aria-label={`Remove ${path}`}
											title="Remove"
											onClick={() => removePath(path)}
										>
											<DeleteIcon size={12} />
										</IconButton>
									</div>
								)}
							</For>
						</div>
					</Show>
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
