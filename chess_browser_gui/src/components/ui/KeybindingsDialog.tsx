import { createMemo, createSignal, For, Show } from "solid-js";
import {
	type ActionId,
	actionRegistry,
	useAction,
	useDispatch,
	useRegisteredActions,
} from "../../actions";
import { useConfig } from "../../stores/configStore";
import { getWindowKind, type WindowKind } from "../../windowKind";
import { Button } from "./Button";
import { DialogFooter } from "./DialogFooter";
import { DialogHeader } from "./DialogHeader";
import { Modal } from "./Modal";
import "./KeybindingsDialog.css";

const DIALOG_TITLES: Record<WindowKind, string> = {
	game: "Game keybindings",
	database: "Database keybindings",
	main: "Main keybindings",
};

const GROUP_HEADINGS: Record<string, string> = {
	game: "Game",
	"game-transfer": "Game transfer",
	move: "Moves",
	"move-edit": "Move editing",
	board: "Board",
	"board-filter": "Board filter",
	engine: "Engine",
	variation: "Variations",
	annotations: "Annotations",
	"context-menu": "Menus",
	explorer: "Explorer",
	table: "Table",
	address: "Address bar",
	"entity-search": "Entity search",
	"name-dialog": "Name dialog",
	app: "Application",
	db: "Database",
	clipboard: "Clipboard",
	dialog: "Dialogs",
};

interface KeybindingEntry {
	id: ActionId;
	label: string;
	bindings: string[];
}

interface KeybindingGroup {
	heading: string;
	entries: KeybindingEntry[];
}

function groupHeading(id: ActionId): string {
	const prefix = id.slice(0, Math.max(id.indexOf("."), 0));
	const heading = GROUP_HEADINGS[prefix];
	if (heading) return heading;
	return prefix.charAt(0).toUpperCase() + prefix.slice(1);
}

function keyParts(binding: string): string[] {
	const primary = navigator.platform.toLowerCase().includes("mac")
		? "Meta"
		: "Ctrl";
	return binding.split("+").map((part) => {
		if (part === "Primary") return primary;
		if (part === "Plus") return "+";
		if (part === "Equals") return "=";
		if (part === "Minus") return "-";
		return part;
	});
}

export function KeybindingsDialog() {
	const dispatch = useDispatch();
	const registeredActions = useRegisteredActions();
	const configStore = useConfig();
	const [open, setOpen] = createSignal(false);
	const title = () => DIALOG_TITLES[getWindowKind()];

	useAction({
		id: "app.toggle-keybindings",
		run: () => setOpen((prev) => !prev),
	});
	useAction({
		id: "dialog.cancel",
		when: () => open(),
		run: () => setOpen(false),
	});

	const close = () => setOpen(false);

	const groups = createMemo<KeybindingGroup[]>(() => {
		const available = new Set(registeredActions());
		const orderedGroups: KeybindingGroup[] = [];
		const byHeading = new Map<string, KeybindingEntry[]>();
		for (const id of Object.keys(actionRegistry) as ActionId[]) {
			if (!available.has(id)) continue;
			const heading = groupHeading(id);
			let entries = byHeading.get(heading);
			if (!entries) {
				entries = [];
				byHeading.set(heading, entries);
				orderedGroups.push({ heading, entries });
			}
			entries.push({
				id,
				label: actionRegistry[id].label,
				bindings: configStore.config()?.keybindings[id] ?? [],
			});
		}
		return orderedGroups;
	});

	const configPath = () => configStore.loadStatus()?.path ?? null;

	return (
		<Show when={open()}>
			<Modal
				onClose={() => dispatch("dialog.cancel")}
				ariaLabel={title()}
				class="keybindings-dialog"
			>
				<DialogHeader
					title={title()}
					subtitle="Read-only list of the actions available in this window"
					close={close}
				/>
				<div class="dialog__body keybindings-dialog__body">
					<For each={groups()}>
						{(group) => (
							<section class="keybindings-dialog__group">
								<h3 class="keybindings-dialog__group-title">{group.heading}</h3>
								<div class="keybindings-dialog__rows">
									<For each={group.entries}>
										{(entry) => (
											<div class="keybindings-dialog__row">
												<span class="keybindings-dialog__label">
													{entry.label}
												</span>
												<span
													class="keybindings-dialog__keys"
													classList={{
														"keybindings-dialog__keys--unassigned":
															entry.bindings.length === 0,
													}}
												>
													<Show
														when={entry.bindings.length > 0}
														fallback={<span>Unassigned</span>}
													>
														<For each={entry.bindings}>
															{(binding) => (
																<span class="keybindings-dialog__binding">
																	<For each={keyParts(binding)}>
																		{(part, index) => (
																			<>
																				<Show when={index() > 0}>
																					<span class="keybindings-dialog__plus">
																						+
																					</span>
																				</Show>
																				<kbd class="keybindings-dialog__key">
																					{part}
																				</kbd>
																			</>
																		)}
																	</For>
																</span>
															)}
														</For>
													</Show>
												</span>
											</div>
										)}
									</For>
								</div>
							</section>
						)}
					</For>
				</div>
				<p class="keybindings-dialog__note">
					<Show
						when={configPath()}
						fallback={
							<>
								Keybindings are read from <code>config.toml</code>. They can be
								edited in its <code>[keybindings]</code> section.
							</>
						}
					>
						{(path) => (
							<>
								Keybindings are read from <code>{path()}</code>. They can be
								edited in the <code>[keybindings]</code> section of that file.
							</>
						)}
					</Show>
				</p>
				<DialogFooter>
					<Button variant="cancel" onClick={() => dispatch("dialog.cancel")}>
						Close
					</Button>
				</DialogFooter>
			</Modal>
		</Show>
	);
}
