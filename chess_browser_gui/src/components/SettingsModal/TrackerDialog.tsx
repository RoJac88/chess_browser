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
import { ChevronDownIcon, DatabaseIcon, DeleteIcon } from "../icons";
import { Badge } from "../ui/Badge";
import { Button } from "../ui/Button";
import { CheckboxRow } from "../ui/CheckboxRow";
import { DialogFooter } from "../ui/DialogFooter";
import { DialogHeader } from "../ui/DialogHeader";
import { Field } from "../ui/Field";
import { IconButton } from "../ui/IconButton";
import { LabeledTextField } from "../ui/LabeledTextField";
import { Modal } from "../ui/Modal";
import { NumberInput } from "../ui/NumberInput";
import { Section } from "../ui/Section";
import { SelectField } from "../ui/SelectField";
import { StatusMessage } from "../ui/StatusMessage";
import { BroadcastPickerDialog } from "./BroadcastPickerDialog";
import "./TrackerDialog.css";

const PROVIDER_OPTIONS = ["lichess", "chess_com"] as const;
const RESOURCE_OPTIONS_LICHESS: TrackerResourceType[] = [
	"player_games",
	"broadcast_games",
];
const RESOURCE_OPTIONS_CHESSCOM: TrackerResourceType[] = ["player_games"];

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
	const [showAdvanced, setShowAdvanced] = createSignal(false);

	const [staleHours, setStaleHours] = createSignal(
		String(
			props.tracker != null
				? Math.max(1, Math.round(props.tracker.staleAfterSecs / 3600))
				: 24,
		),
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

	createEffect(() => {
		const p = provider();
		const r = resource();
		void getTrackerCapabilities(p, r)
			.then(setCapabilities)
			.catch(() => setCapabilities(null));
	});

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

	const changeProvider = (value: string | null) => {
		const next = value === "chess_com" ? "chess_com" : "lichess";
		if (next === provider()) return;
		setProvider(next);
		if (next === "chess_com" && resource() === "broadcast_games") {
			setResource("player_games");
		}
		resetCapabilityFilters();
	};

	const changeResource = (value: string | null) => {
		const next: TrackerResourceType =
			value === "broadcast_games" ? "broadcast_games" : "player_games";
		if (next === resource()) return;
		setResource(next);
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
		const trimmedName = name().trim();
		if (!trimmedName) {
			setError("A tracker name is required.");
			return;
		}
		if (resource() === "player_games" && !username().trim()) {
			setError("A player username is required.");
			return;
		}
		if (resource() === "broadcast_games" && !broadcast().trim()) {
			setError("A broadcast id or URL is required.");
			return;
		}
		const staleAfterSecs =
			Math.max(1, Math.round(Number(staleHours()) || 24)) * 3600;
		const input = {
			name: trimmedName,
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
			const saved = props.tracker
				? await updateTracker(props.tracker.id, input)
				: await createTracker(input);
			for (const path of addedPaths()) {
				await associateTracker(saved.id, path);
			}
			if (props.tracker) {
				for (const path of removedPaths()) {
					await disassociateTracker(props.tracker.id, path);
				}
			}
			props.onSaved();
		} catch (e) {
			setError(extractError(e).message);
		} finally {
			setSaving(false);
		}
	};

	return (
		<Modal
			wide
			busy={saving()}
			onClose={props.onClose}
			ariaLabel={isEdit ? "Edit tracker" : "New tracker"}
		>
			<DialogHeader
				title={isEdit ? "Edit tracker" : "New tracker"}
				subtitle={
					isEdit
						? "Provider and resource type cannot be changed."
						: "Follow a player or a Lichess broadcast."
				}
				close={props.onClose}
			/>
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

				<Section title="Configuration">
					<div class="tracker-dialog__config">
						<Field label="Name">
							<LabeledTextField
								value={name()}
								onChange={setName}
								placeholder="e.g. Hikaru's rated games"
								ariaLabel="Tracker name"
								autofocus
							/>
						</Field>
						<div class="tracker-dialog__row">
							<Field label="Provider">
								<SelectField<string>
									options={[...PROVIDER_OPTIONS]}
									optionValue={(value) => value}
									optionLabel={(value) =>
										value === "lichess" ? "Lichess" : "Chess.com"
									}
									value={provider()}
									onChange={changeProvider}
									disabled={isEdit}
									ariaLabel="Provider"
								/>
							</Field>
							<Field label="Resource">
								<SelectField<string>
									options={
										provider() === "lichess"
											? RESOURCE_OPTIONS_LICHESS
											: RESOURCE_OPTIONS_CHESSCOM
									}
									optionValue={(value) => value}
									optionLabel={(value) =>
										value === "broadcast_games" ? "Broadcast" : "Player games"
									}
									value={resource()}
									onChange={changeResource}
									disabled={isEdit}
									ariaLabel="Resource type"
								/>
							</Field>
						</div>
						<Show
							when={resource() === "player_games"}
							fallback={
								<Field
									label="Broadcast"
									hint="A Lichess broadcast id (8 characters) or its URL. Use Browse to pick an event."
								>
									<div class="tracker-dialog__broadcast-row">
										<LabeledTextField
											value={broadcast()}
											onChange={setBroadcast}
											placeholder="AbCd1234 or https://lichess.org/broadcast/…"
											ariaLabel="Broadcast id or URL"
										/>
										<Button
											size="sm"
											onClick={() => setBroadcastPickerOpen(true)}
										>
											Browse…
										</Button>
									</div>
								</Field>
							}
						>
							<Field label="Player username">
								<LabeledTextField
									value={username()}
									onChange={setUsername}
									placeholder="e.g. DrNykterstein"
									ariaLabel="Player username"
								/>
							</Field>
						</Show>
						<Field
							label="Refresh interval (hours)"
							hint="How long a successful run stays fresh before it is due again."
						>
							<NumberInput
								defaultValue={staleHours()}
								value={staleHours()}
								min={1}
								max={8760}
								onInput={setStaleHours}
								ariaLabel="Freshness window in hours"
							/>
						</Field>
					</div>
				</Section>

				<Section
					title="Filters"
					description="Leave empty to include everything."
				>
					<div class="tracker-dialog__filters">
						<div class="tracker-dialog__row">
							<Show when={capabilities()?.supportsRated}>
								<Field label="Rated">
									<SelectField<string>
										options={["any", "rated", "casual"]}
										optionValue={(value) => value}
										optionLabel={(value) =>
											value === "any"
												? "Any"
												: value === "rated"
													? "Rated"
													: "Casual"
										}
										value={rated()}
										onChange={(value) =>
											setRated(
												value === "rated"
													? "rated"
													: value === "casual"
														? "casual"
														: "any",
											)
										}
										ariaLabel="Rated"
									/>
								</Field>
							</Show>
							<Show when={capabilities()?.playerScoped}>
								<Field label="Color">
									<SelectField<string>
										options={["any", "white", "black"]}
										optionValue={(value) => value}
										optionLabel={(value) =>
											value === "any"
												? "Any"
												: value === "white"
													? "White"
													: "Black"
										}
										value={color()}
										onChange={(value) =>
											setColor(
												value === "white"
													? "white"
													: value === "black"
														? "black"
														: "any",
											)
										}
										ariaLabel="Color"
									/>
								</Field>
							</Show>
							<Show when={capabilities()?.playerScoped}>
								<Field label="Opponent">
									<LabeledTextField
										value={opponent()}
										onChange={setOpponent}
										placeholder="Any opponent"
										ariaLabel="Opponent"
									/>
								</Field>
							</Show>
						</div>

						<Show when={(capabilities()?.timeControls.length ?? 0) > 0}>
							<Field label="Time controls">
								<div class="tracker-dialog__checks">
									<For each={capabilities()?.timeControls ?? []}>
										{(value) => (
											<CheckboxRow
												checked={timeControls().has(value)}
												onChange={(checked) =>
													toggleTimeControl(value, checked)
												}
												label={TIME_CONTROL_LABELS[value]}
											/>
										)}
									</For>
								</div>
							</Field>
						</Show>

						<Show when={(capabilities()?.variants.length ?? 0) > 0}>
							<Field label="Variants">
								<div class="tracker-dialog__checks">
									<For each={capabilities()?.variants ?? []}>
										{(value) => (
											<CheckboxRow
												checked={variants().has(value)}
												onChange={(checked) => toggleVariant(value, checked)}
												label={VARIANT_LABELS[value]}
											/>
										)}
									</For>
								</div>
							</Field>
						</Show>
					</div>

					<Button
						variant="ghost"
						size="sm"
						class="tracker-dialog__advanced-toggle"
						onClick={() => setShowAdvanced((value) => !value)}
					>
						<ChevronDownIcon
							size={12}
							class={showAdvanced() ? "tracker-dialog__chevron--open" : ""}
						/>
						Advanced
					</Button>

					<Show when={showAdvanced()}>
						<div class="tracker-dialog__advanced">
							<div class="tracker-dialog__row">
								<Field label="Since">
									<input
										type="date"
										class="text-input"
										value={since()}
										onInput={(event) => setSince(event.currentTarget.value)}
										aria-label="Since date"
									/>
								</Field>
								<Field label="Until">
									<input
										type="date"
										class="text-input"
										value={until()}
										onInput={(event) => setUntil(event.currentTarget.value)}
										aria-label="Until date"
									/>
								</Field>
								<Field
									label="Max games per run"
									hint="Run budget; leave empty for the default."
								>
									<NumberInput
										defaultValue={maxGames()}
										value={maxGames()}
										min={1}
										onInput={setMaxGames}
										placeholder="10000"
										ariaLabel="Max games per run"
									/>
								</Field>
							</div>

							<For each={flagExtras()}>
								{(option) => {
									const value = () => extras().get(option.key);
									return (
										<Field label={option.key} hint={option.description}>
											<SelectField<string>
												options={["default", "yes", "no"]}
												optionValue={(v) => v}
												optionLabel={(v) =>
													v === "default"
														? "Default"
														: v === "yes"
															? "Yes"
															: "No"
												}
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
												ariaLabel={option.key}
											/>
										</Field>
									);
								}}
							</For>

							<For each={numberExtras()}>
								{(option) => {
									const value = () => extras().get(option.key);
									return (
										<Field label={option.key} hint={option.description}>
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
												ariaLabel={option.key}
											/>
										</Field>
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
										<Field label={option.key} hint={option.description}>
											<LabeledTextField
												value={text()}
												onChange={(v) =>
													setExtra(option.key, v.trim() === "" ? undefined : v)
												}
												ariaLabel={option.key}
											/>
										</Field>
									);
								}}
							</For>
						</div>
					</Show>
				</Section>

				<Section
					title="Databases"
					description="Chess Browser databases this tracker imports into."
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
										<span class="tracker-dialog__association-path" title={path}>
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
						<Show
							when={
								stagedAssociations().existing.length === 0 &&
								stagedAssociations().added.length === 0
							}
						>
							<p class="tracker-dialog__empty">
								Not associated with any database yet.
							</p>
						</Show>
					</div>
					<div class="tracker-dialog__associations-toolbar">
						<Button size="sm" onClick={() => setPickerOpen(true)}>
							<DatabaseIcon size={13} />
							Add database…
						</Button>
					</div>
				</Section>
			</div>
			<DialogFooter>
				<Button variant="cancel" onClick={props.onClose} disabled={saving()}>
					Cancel
				</Button>
				<Button
					variant="primary"
					onClick={() => void save()}
					disabled={saving()}
				>
					{isEdit ? "Save" : "Create"}
				</Button>
			</DialogFooter>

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
					onSelect={(id) => {
						setBroadcast(id);
						setBroadcastPickerOpen(false);
					}}
					onClose={() => setBroadcastPickerOpen(false)}
				/>
			</Show>
		</Modal>
	);
}
