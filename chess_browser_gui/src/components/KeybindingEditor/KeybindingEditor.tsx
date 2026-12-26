import {
	createMemo,
	createSignal,
	For,
	Index,
	type JSX,
	onMount,
	Show,
} from "solid-js";
import { type ActionId, actionRegistry } from "../../actions";
import { getDefaultKeybindings } from "../../commands";
import {
	actionContext,
	contextInWindow,
	findConflicts,
	KEY_CONTEXTS,
	KEYMAP_GROUPS,
	type KeyContextId,
	type KeymapGroup,
} from "../../keymap";
import {
	bindingSearchTerms,
	bindingSpokenLabel,
	normalizeBinding,
	sameShortcuts,
} from "../../lib/keybindings";
import { showError } from "../../notify";
import { useConfig } from "../../stores/configStore";
import type { WindowKind } from "../../windowKind";
import {
	AddIcon,
	CloseIcon,
	KeyboardIcon,
	SearchIcon,
	UndoIcon,
	WarningIcon,
} from "../icons";
import { Button } from "../ui/Button";
import { ConfirmDialog } from "../ui/ConfirmDialog";
import { EmptyState } from "../ui/EmptyState";
import { IconButton } from "../ui/IconButton";
import { Section } from "../ui/Section";
import { SegmentedControl, type SegmentOption } from "../ui/SegmentedControl";
import { TextInput } from "../ui/TextInput";
import { createKeyCapture, type KeyCapture } from "./createKeyCapture";
import { HeldKeys, KeyCombo } from "./KeyCombo";
import "./KeybindingEditor.css";

type View = "all" | "customized" | "conflicts";
type Keybindings = Record<string, string[]>;

let defaultsRequest: Promise<Keybindings> | undefined;

/** The built-in keybindings, fetched once per window. */
function loadDefaults(): Promise<Keybindings> {
	defaultsRequest ??= getDefaultKeybindings().catch((error: unknown) => {
		defaultsRequest = undefined;
		throw error;
	});
	return defaultsRequest;
}

const GROUPED_ACTIONS: readonly ActionId[] = KEYMAP_GROUPS.flatMap((group) =>
	group.sets.flatMap((set) => set.actions),
);

function groupActions(group: KeymapGroup): ActionId[] {
	return group.sets.flatMap((set) => [...set.actions]);
}

function contextOf(id: ActionId): KeyContextId {
	return actionContext(id) as KeyContextId;
}

/** "A", "A and B", "A, B and C". */
function joinList(items: string[]): string {
	if (items.length <= 1) return items.join("");
	return `${items.slice(0, -1).join(", ")} and ${items[items.length - 1]}`;
}

interface KeybindingEditorProps {
	/** Show only the actions of this window kind; all of them by default. */
	window?: WindowKind;
	/** Focus the search field on mount (inside a Modal). */
	autofocus?: boolean;
}

/**
 * Lists the bindable actions by group and edits their shortcuts in place;
 * every change is saved to config.toml at once. Search by name or key,
 * "find by shortcut" (press a key to see what it does) and the
 * customized/conflicts views keep the long list manageable; the rarely
 * changed keys of pickers and dialogs start collapsed.
 */
export function KeybindingEditor(props: KeybindingEditorProps) {
	const configStore = useConfig();
	const capture = createKeyCapture();
	const [defaults, setDefaults] = createSignal<Keybindings | null>(null);
	const [query, setQuery] = createSignal("");
	const [keyFilter, setKeyFilter] = createSignal<string | null>(null);
	const [view, setView] = createSignal<View>("all");
	const [expanded, setExpanded] = createSignal<ReadonlySet<string>>(new Set());
	const [confirmingReset, setConfirmingReset] = createSignal(false);

	onMount(() => {
		loadDefaults().then(setDefaults, () => {
			// Without defaults there is nothing to compare or reset to; the
			// editor still edits.
		});
	});

	const keybindings = (): Keybindings =>
		configStore.config()?.keybindings ?? {};
	const bindingsOf = (id: ActionId): string[] => keybindings()[id] ?? [];
	const isCustomized = (id: ActionId): boolean => {
		const builtIn = defaults();
		return (
			builtIn !== null && !sameShortcuts(bindingsOf(id), builtIn[id] ?? [])
		);
	};
	const conflicts = createMemo(() => findConflicts(keybindings()));

	const available = GROUPED_ACTIONS.filter(
		(id) => !props.window || contextInWindow(contextOf(id), props.window),
	);
	const customizedCount = createMemo(
		() => available.filter(isCustomized).length,
	);
	const allCustomizedCount = createMemo(
		() => GROUPED_ACTIONS.filter(isCustomized).length,
	);
	const conflictCount = createMemo(
		() => available.filter((id) => conflicts().has(id)).length,
	);

	const terms = createMemo(() =>
		query().trim().toLowerCase().split(/\s+/).filter(Boolean),
	);
	const filtering = () =>
		terms().length > 0 || keyFilter() !== null || view() !== "all";

	const matches = (id: ActionId, group: KeymapGroup): boolean => {
		if (view() === "customized" && !isCustomized(id)) return false;
		if (view() === "conflicts" && !conflicts().has(id)) return false;
		const bindings = bindingsOf(id);
		const filter = keyFilter();
		if (filter) {
			const trigger = normalizeBinding(filter);
			if (!bindings.some((binding) => normalizeBinding(binding) === trigger))
				return false;
		}
		if (terms().length === 0) return true;
		const haystack = [
			actionRegistry[id].label,
			group.label,
			KEY_CONTEXTS[contextOf(id)].label,
			...bindings.flatMap((binding) => bindingSearchTerms(binding)),
		]
			.join("\n")
			.toLowerCase();
		return terms().every((term) => haystack.includes(term));
	};

	const visible = createMemo(
		() =>
			new Map(
				KEYMAP_GROUPS.map((group) => [
					group.id,
					groupActions(group).filter(
						(id) => available.includes(id) && matches(id, group),
					),
				]),
			),
	);
	const visibleCount = () =>
		[...visible().values()].reduce((sum, ids) => sum + ids.length, 0);

	// --- Editing; every edit saves the whole table at once. ---

	const save = async (changes: Keybindings) => {
		const saved = await configStore.saveKeybindings({
			...keybindings(),
			...changes,
		});
		if (!saved)
			showError("Shortcut not saved", "config.toml could not be written.");
	};

	const hasTrigger = (bindings: string[], binding: string) => {
		const trigger = normalizeBinding(binding);
		return bindings.some((other) => normalizeBinding(other) === trigger);
	};

	const addBinding = (id: ActionId, binding: string) => {
		const current = bindingsOf(id);
		if (hasTrigger(current, binding)) return;
		void save({ [id]: [...current, binding] });
	};

	const replaceBinding = (id: ActionId, index: number, binding: string) => {
		const current = bindingsOf(id);
		const rest = current.filter((_, i) => i !== index);
		// The action already has the new key elsewhere: just drop this one.
		const next = hasTrigger(rest, binding)
			? rest
			: current.map((old, i) => (i === index ? binding : old));
		void save({ [id]: next });
	};

	const removeBinding = (id: ActionId, index: number) => {
		void save({ [id]: bindingsOf(id).filter((_, i) => i !== index) });
	};

	const resetAction = (id: ActionId) => {
		const builtIn = defaults();
		if (builtIn) void save({ [id]: [...(builtIn[id] ?? [])] });
	};

	const keepOnlyHere = (binding: string, others: ActionId[]) => {
		const trigger = normalizeBinding(binding);
		const changes: Keybindings = {};
		for (const other of others)
			changes[other] = bindingsOf(other).filter(
				(key) => normalizeBinding(key) !== trigger,
			);
		void save(changes);
	};

	const resetAll = () => {
		setConfirmingReset(false);
		const builtIn = defaults();
		if (!builtIn) return;
		const changes: Keybindings = {};
		for (const id of GROUPED_ACTIONS) changes[id] = [...(builtIn[id] ?? [])];
		void save(changes);
	};

	// --- Find by shortcut ---

	const findingByKey = () => capture.owner() === "search";
	const toggleFindByKey = (anchor: HTMLElement) => {
		if (findingByKey()) capture.stop();
		else if (keyFilter() !== null) setKeyFilter(null);
		else
			capture.start(
				"search",
				(binding) => {
					setQuery("");
					setKeyFilter(binding);
				},
				anchor,
			);
	};

	const viewOptions = createMemo(() => {
		const options: SegmentOption<View>[] = [
			{ value: "all", label: "All" },
			{
				value: "customized",
				label:
					customizedCount() > 0
						? `Customized (${customizedCount()})`
						: "Customized",
			},
		];
		if (conflictCount() > 0 || view() === "conflicts")
			options.push({
				value: "conflicts",
				label: `Conflicts (${conflictCount()})`,
			});
		return options;
	});

	const emptyMessage = (): JSX.Element => {
		const filter = keyFilter();
		if (filter)
			return (
				<>
					No action uses <KeyCombo binding={filter} />
					{props.window ? " in this window" : ""}.
				</>
			);
		if (terms().length > 0) return `No shortcuts match “${query().trim()}”.`;
		if (view() === "customized") return "No shortcuts have been changed.";
		return "No shortcuts conflict.";
	};

	const toggleGroup = (id: string) =>
		setExpanded((current) => {
			const next = new Set(current);
			if (next.has(id)) next.delete(id);
			else next.add(id);
			return next;
		});

	const configPath = () => configStore.loadStatus()?.path ?? "config.toml";

	return (
		<div class="keymap">
			<div class="keymap__toolbar">
				<div class="keymap__search">
					<TextInput
						type="search"
						value={query()}
						onInput={(event) => {
							setKeyFilter(null);
							setQuery(event.currentTarget.value);
						}}
						onKeyDown={(event) => {
							if (
								event.key === "Backspace" &&
								query() === "" &&
								keyFilter() !== null
							)
								setKeyFilter(null);
						}}
						placeholder={
							findingByKey()
								? "Press a shortcut…"
								: keyFilter() !== null
									? ""
									: "Search actions or keys"
						}
						aria-label={
							keyFilter() !== null
								? `Search shortcuts, showing actions on ${bindingSpokenLabel(keyFilter() as string)}`
								: "Search shortcuts"
						}
						autocomplete="off"
						spellcheck={false}
						autofocus={props.autofocus}
						leading={
							<span class="keymap__search-leading">
								<SearchIcon size={12} />
								<Show when={keyFilter()}>
									{(binding) => <KeyCombo binding={binding()} />}
								</Show>
							</span>
						}
					/>
				</div>
				<IconButton
					active={findingByKey() || keyFilter() !== null}
					aria-pressed={findingByKey() || keyFilter() !== null}
					aria-label="Find by shortcut"
					title={
						keyFilter() !== null
							? "Clear the shortcut filter"
							: "Find by shortcut: press keys to see what they do"
					}
					onClick={(event) => toggleFindByKey(event.currentTarget)}
				>
					<KeyboardIcon size={14} />
				</IconButton>
				<SegmentedControl
					size="sm"
					ariaLabel="Shortcuts to show"
					options={viewOptions()}
					value={view()}
					onChange={setView}
				/>
			</div>

			<div class="keymap__list">
				<For each={KEYMAP_GROUPS}>
					{(group) => {
						const ids = () => visible().get(group.id) ?? [];
						const collapsed = () =>
							!!group.secondary && !filtering() && !expanded().has(group.id);
						return (
							<Show when={ids().length > 0}>
								<Section
									variant="divider"
									class="keymap-group"
									title={group.label}
									description={group.description}
									action={
										group.secondary && !filtering() ? (
											<Button
												size="sm"
												variant="ghost"
												aria-expanded={!collapsed()}
												onClick={() => toggleGroup(group.id)}
											>
												{collapsed() ? `Show ${ids().length}` : "Hide"}
											</Button>
										) : undefined
									}
								>
									<Show when={!collapsed()}>
										<div class="keymap-group__rows">
											<For each={ids()}>
												{(id) => (
													<KeymapRow
														id={id}
														showContext={group.sets.length > 1}
														bindings={bindingsOf(id)}
														defaults={defaults()?.[id] ?? null}
														customized={isCustomized(id)}
														conflicts={conflicts().get(id)}
														capture={capture}
														onAdd={(binding) => addBinding(id, binding)}
														onReplace={(index, binding) =>
															replaceBinding(id, index, binding)
														}
														onRemove={(index) => removeBinding(id, index)}
														onReset={() => resetAction(id)}
														onKeepOnlyHere={keepOnlyHere}
													/>
												)}
											</For>
										</div>
									</Show>
								</Section>
							</Show>
						);
					}}
				</For>
				<Show when={visibleCount() === 0}>
					<EmptyState variant="padded" message={emptyMessage()} />
				</Show>
			</div>

			<div class="keymap__footer">
				<span class="keymap__path" title={configPath()}>
					Saved to <code>{configPath()}</code>
				</span>
				<Button
					size="sm"
					variant="ghost"
					disabled={allCustomizedCount() === 0}
					onClick={() => setConfirmingReset(true)}
				>
					Reset all…
				</Button>
			</div>

			<Show when={confirmingReset()}>
				<ConfirmDialog
					title="Reset all shortcuts?"
					message={`${allCustomizedCount()} changed ${
						allCustomizedCount() === 1 ? "action goes" : "actions go"
					} back to the default keys, in every window.`}
					confirmLabel="Reset all"
					danger
					onConfirm={resetAll}
					onCancel={() => setConfirmingReset(false)}
				/>
			</Show>
		</div>
	);
}

interface KeymapRowProps {
	id: ActionId;
	/** Name the row's context (its group mixes several). */
	showContext: boolean;
	bindings: string[];
	/** Null until the built-in keys are known. */
	defaults: string[] | null;
	customized: boolean;
	conflicts: ReadonlyMap<string, ActionId[]> | undefined;
	capture: KeyCapture;
	onAdd: (binding: string) => void;
	onReplace: (index: number, binding: string) => void;
	onRemove: (index: number) => void;
	onReset: () => void;
	onKeepOnlyHere: (binding: string, others: ActionId[]) => void;
}

function KeymapRow(props: KeymapRowProps) {
	const label = actionRegistry[props.id].label;
	const context = contextOf(props.id);
	const addSlot = `${props.id}#add`;
	const slot = (index: number) => `${props.id}#${index}`;
	const capturing = () =>
		props.capture.owner()?.startsWith(`${props.id}#`) ?? false;
	let addButton: HTMLButtonElement | undefined;

	const toggleCapture = (
		owner: string,
		onBinding: (binding: string) => void,
		anchor: HTMLElement,
	) => {
		if (props.capture.owner() === owner) props.capture.stop();
		else props.capture.start(owner, onBinding, anchor);
	};

	const conflictNotes = () =>
		props.bindings.flatMap((binding) => {
			const others = props.conflicts?.get(normalizeBinding(binding));
			return others ? [{ binding, others }] : [];
		});

	/** “Flip board”, or “Open settings” (File explorer) when the other
	 * action lives in another context. */
	const otherNames = (others: ActionId[]) =>
		joinList(
			others.map((other) => {
				const name = `“${actionRegistry[other].label}”`;
				const otherContext = contextOf(other);
				return otherContext === context
					? name
					: `${name} (${KEY_CONTEXTS[otherContext].label})`;
			}),
		);

	const resetTitle = () => {
		const builtIn = props.defaults ?? [];
		return builtIn.length > 0
			? `Reset to ${builtIn.map((binding) => bindingSpokenLabel(binding)).join(", ")}`
			: "Reset to no shortcut";
	};

	return (
		<div
			class="keymap-row"
			classList={{ "keymap-row--capturing": capturing() }}
		>
			<div class="keymap-row__text">
				<span class="keymap-row__label">{label}</span>
				<Show
					when={capturing()}
					fallback={
						<Show when={props.showContext}>
							<span class="keymap-row__caption">
								{KEY_CONTEXTS[context].label}
							</span>
						</Show>
					}
				>
					<span
						class="keymap-row__caption keymap-row__caption--capturing"
						aria-live="polite"
					>
						Press the new shortcut. Esc cancels.
					</span>
				</Show>
			</div>

			<div class="keymap-row__keys">
				<IconButton
					size="sm"
					variant="primary"
					class="keymap-row__reset"
					classList={{ "keymap-row__reset--hidden": !props.customized }}
					aria-label={`Reset ${label}`}
					title={resetTitle()}
					onClick={() => props.onReset()}
				>
					<UndoIcon size={11} />
				</IconButton>
				<Index each={props.bindings}>
					{(binding, index) => {
						const capturingThis = () => props.capture.owner() === slot(index);
						const spoken = () => bindingSpokenLabel(binding());
						const conflicted = () =>
							props.conflicts?.has(normalizeBinding(binding())) ?? false;
						return (
							<span
								class="keymap-chip"
								classList={{
									"keymap-chip--conflict": conflicted() && !capturingThis(),
									"keymap-chip--capturing": capturingThis(),
								}}
							>
								<Button
									variant="ghost"
									size="sm"
									class="keymap-chip__keys"
									aria-label={
										capturingThis()
											? "Press the new shortcut"
											: `Change shortcut ${spoken()}`
									}
									title="Change"
									onClick={(event) =>
										toggleCapture(
											slot(index),
											(next) => props.onReplace(index, next),
											event.currentTarget,
										)
									}
								>
									<Show
										when={capturingThis()}
										fallback={<KeyCombo binding={binding()} />}
									>
										<CaptureHint held={props.capture.held()} />
									</Show>
								</Button>
								<IconButton
									size="sm"
									class="keymap-chip__remove"
									aria-label={`Remove shortcut ${spoken()}`}
									title="Remove"
									onClick={() => {
										props.onRemove(index);
										addButton?.focus();
									}}
								>
									<CloseIcon size={9} />
								</IconButton>
							</span>
						);
					}}
				</Index>
				<Show when={props.capture.owner() === addSlot}>
					<span class="keymap-chip keymap-chip--capturing keymap-chip--pending">
						<CaptureHint held={props.capture.held()} />
					</span>
				</Show>
				<IconButton
					ref={addButton}
					size="sm"
					class="keymap-row__add"
					active={props.capture.owner() === addSlot}
					aria-label={`Add shortcut for ${label}`}
					title="Add shortcut"
					onClick={(event) =>
						toggleCapture(addSlot, props.onAdd, event.currentTarget)
					}
				>
					<AddIcon size={10} />
				</IconButton>
			</div>

			<For each={conflictNotes()}>
				{(note) => (
					<div class="keymap-row__conflict" role="note">
						<WarningIcon size={11} />
						<span>
							<KeyCombo binding={note.binding} /> also runs{" "}
							{otherNames(note.others)}.
						</span>
						<Button
							size="sm"
							variant="ghost"
							onClick={() => props.onKeepOnlyHere(note.binding, note.others)}
						>
							Keep only here
						</Button>
					</div>
				)}
			</For>
		</div>
	);
}

/** What a chip shows while capturing: the modifiers held so far, or a
 * prompt. */
function CaptureHint(props: { held: string[] }) {
	return (
		<Show
			when={props.held.length > 0}
			fallback={<span class="keymap-chip__prompt">Press keys…</span>}
		>
			<HeldKeys keys={props.held} />
			<span class="keymap-chip__prompt">…</span>
		</Show>
	);
}
