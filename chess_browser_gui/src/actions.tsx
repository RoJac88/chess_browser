import {
	type Accessor,
	createContext,
	createEffect,
	createSignal,
	type JSX,
	onCleanup,
	onMount,
	useContext,
} from "solid-js";

export type ActionId = keyof typeof actionRegistry;

export interface ActionDef {
	id: string;
	label: string;
}

export const actionRegistry = {
	"game.save": { id: "game.save", label: "Save game" },
	"game.copy": { id: "game.copy", label: "Copy game" },
	"game.paste": { id: "game.paste", label: "Paste game or position" },
	"game.undo": { id: "game.undo", label: "Undo" },
	"game.redo": { id: "game.redo", label: "Redo" },
	"game.play-pause": { id: "game.play-pause", label: "Play / Pause" },
	"game.edit-metadata": { id: "game.edit-metadata", label: "Edit metadata" },
	"game.set-position": { id: "game.set-position", label: "Set up position" },
	"game.set-position-confirm": {
		id: "game.set-position-confirm",
		label: "Confirm set up position",
	},
	"game.clear-annotations": {
		id: "game.clear-annotations",
		label: "Clear annotations",
	},
	"move.advance": { id: "move.advance", label: "Next move" },
	"move.advance-mainline": {
		id: "move.advance-mainline",
		label: "Next move (mainline only)",
	},
	"move.back": { id: "move.back", label: "Previous move" },
	"move.first": { id: "move.first", label: "First move" },
	"move.last": { id: "move.last", label: "Last move" },
	"move.insert": { id: "move.insert", label: "Insert move (prompt)" },
	"move.insert-mainline": {
		id: "move.insert-mainline",
		label: "Insert move as mainline",
	},
	"move.insert-variation": {
		id: "move.insert-variation",
		label: "Insert move as variation",
	},
	"move.insert-engine-move": {
		id: "move.insert-engine-move",
		label: "Insert engine move (prompt)",
	},
	"move.insert-engine-move-mainline": {
		id: "move.insert-engine-move-mainline",
		label: "Insert engine move as mainline",
	},
	"move.insert-engine-move-variation": {
		id: "move.insert-engine-move-variation",
		label: "Insert engine move as variation",
	},
	"move.jump-to-ply": { id: "move.jump-to-ply", label: "Jump to move" },
	"move.user-move": { id: "move.user-move", label: "Play board move" },
	"move.promote-pawn": { id: "move.promote-pawn", label: "Promote pawn" },
	"move.cancel-promotion": {
		id: "move.cancel-promotion",
		label: "Cancel promotion",
	},
	"move.cancel-insert": {
		id: "move.cancel-insert",
		label: "Cancel move insertion",
	},
	"game.dismiss-menus": { id: "game.dismiss-menus", label: "Close game menus" },
	"game.edit-comment": { id: "game.edit-comment", label: "Edit comment" },
	"game.edit-initial-comment": {
		id: "game.edit-initial-comment",
		label: "Edit initial comment",
	},
	"game.edit-annotations": {
		id: "game.edit-annotations",
		label: "Edit annotations",
	},
	"game.remove-comment": { id: "game.remove-comment", label: "Remove comment" },
	"game.remove-drawings": {
		id: "game.remove-drawings",
		label: "Remove drawings",
	},
	"game.delete-variation": {
		id: "game.delete-variation",
		label: "Delete variation",
	},
	"game.promote-variation": {
		id: "game.promote-variation",
		label: "Promote variation",
	},
	"game.delete-from-here": {
		id: "game.delete-from-here",
		label: "Delete from here",
	},
	"game.toggle-clocks-hidden": {
		id: "game.toggle-clocks-hidden",
		label: "Hide clocks",
	},
	"game.toggle-clocks-seconds": {
		id: "game.toggle-clocks-seconds",
		label: "Show clock seconds",
	},
	"game.toggle-clocks-fractional": {
		id: "game.toggle-clocks-fractional",
		label: "Show fractional seconds",
	},
	"board.flip": { id: "board.flip", label: "Flip board" },
	"board.toggle-drawings": {
		id: "board.toggle-drawings",
		label: "Toggle board drawings",
	},
	"board.toggle-nav": {
		id: "board.toggle-nav",
		label: "Toggle navigation buttons",
	},
	"board.change-drawings": {
		id: "board.change-drawings",
		label: "Change board drawings",
	},
	"board.open-settings": {
		id: "board.open-settings",
		label: "Open board settings",
	},
	"engine.toggle": { id: "engine.toggle", label: "Toggle engine analysis" },
	"engine.enable": { id: "engine.enable", label: "Turn engine analysis on" },
	"engine.disable": { id: "engine.disable", label: "Turn engine analysis off" },
	"engine.increase-lines": {
		id: "engine.increase-lines",
		label: "Increase engine lines",
	},
	"engine.decrease-lines": {
		id: "engine.decrease-lines",
		label: "Decrease engine lines",
	},
	"engine.open-pane": { id: "engine.open-pane", label: "Open engine pane" },
	"engine.close-pane": { id: "engine.close-pane", label: "Close engine pane" },
	"engine.toggle-pane": {
		id: "engine.toggle-pane",
		label: "Toggle engine pane",
	},
	"engine.toggle-pause": {
		id: "engine.toggle-pause",
		label: "Pause or resume engine analysis",
	},
	"engine.open-settings": {
		id: "engine.open-settings",
		label: "Open engine settings",
	},
	"variation.select": { id: "variation.select", label: "Select variation" },
	"variation.previous": {
		id: "variation.previous",
		label: "Previous variation",
	},
	"variation.next": { id: "variation.next", label: "Next variation" },
	"variation.confirm": { id: "variation.confirm", label: "Choose variation" },
	"variation.cancel": { id: "variation.cancel", label: "Cancel variation" },
	"game.paste-as-mainline": {
		id: "game.paste-as-mainline",
		label: "Paste as mainline",
	},
	"game.paste-as-variation": {
		id: "game.paste-as-variation",
		label: "Paste as variation",
	},
	"game.cancel-paste": { id: "game.cancel-paste", label: "Cancel paste" },
	"game.save-confirm": { id: "game.save-confirm", label: "Confirm save game" },
	"game-transfer.confirm": {
		id: "game-transfer.confirm",
		label: "Confirm game transfer",
	},
	"game-transfer.cancel": {
		id: "game-transfer.cancel",
		label: "Cancel game transfer",
	},
	"game-transfer.abort": {
		id: "game-transfer.abort",
		label: "Abort game transfer",
	},
	"move-edit.save": { id: "move-edit.save", label: "Save move edit" },
	"annotations.clear.confirm": {
		id: "annotations.clear.confirm",
		label: "Clear annotations",
	},
	"context-menu.dismiss": {
		id: "context-menu.dismiss",
		label: "Close context menu",
	},
	"board-filter.clear-palette": {
		id: "board-filter.clear-palette",
		label: "Clear board palette",
	},
	"explorer.select-next": {
		id: "explorer.select-next",
		label: "Next explorer item",
	},
	"explorer.select-previous": {
		id: "explorer.select-previous",
		label: "Previous explorer item",
	},
	"explorer.activate": { id: "explorer.activate", label: "Open explorer item" },
	"explorer.clear-selection": {
		id: "explorer.clear-selection",
		label: "Clear explorer selection",
	},
	"explorer.select-all": {
		id: "explorer.select-all",
		label: "Select all explorer items",
	},
	"explorer.navigate-back": {
		id: "explorer.navigate-back",
		label: "Navigate back",
	},
	"explorer.go-up": { id: "explorer.go-up", label: "Navigate up" },
	"table.select-row": { id: "table.select-row", label: "Select row" },
	"table.range-select": {
		id: "table.range-select",
		label: "Range select rows",
	},
	"table.toggle-select": {
		id: "table.toggle-select",
		label: "Toggle row selection",
	},
	"table.select-next": { id: "table.select-next", label: "Next table row" },
	"table.select-previous": {
		id: "table.select-previous",
		label: "Previous table row",
	},
	"table.select-first": { id: "table.select-first", label: "First table row" },
	"table.select-last": { id: "table.select-last", label: "Last table row" },
	"table.extend-selection-down": {
		id: "table.extend-selection-down",
		label: "Extend selection down",
	},
	"table.extend-selection-up": {
		id: "table.extend-selection-up",
		label: "Extend selection up",
	},
	"table.extend-selection-first": {
		id: "table.extend-selection-first",
		label: "Extend selection to first row",
	},
	"table.extend-selection-last": {
		id: "table.extend-selection-last",
		label: "Extend selection to last row",
	},
	"table.page-up": { id: "table.page-up", label: "Page up in table" },
	"table.page-down": { id: "table.page-down", label: "Page down in table" },
	"table.activate": { id: "table.activate", label: "Open table row" },
	"table.clear-selection": {
		id: "table.clear-selection",
		label: "Clear table selection",
	},
	"table.select-all": {
		id: "table.select-all",
		label: "Select all table rows",
	},
	"table.copy": { id: "table.copy", label: "Copy table rows" },
	"table.paste": { id: "table.paste", label: "Paste table rows" },
	"table.delete": { id: "table.delete", label: "Delete table rows" },
	"address.navigate": { id: "address.navigate", label: "Navigate address" },
	"entity-search.submit": {
		id: "entity-search.submit",
		label: "Submit entity search",
	},
	"name-dialog.submit": { id: "name-dialog.submit", label: "Submit name" },
	"game.new-game": { id: "game.new-game", label: "New game" },
	"app.open-settings": { id: "app.open-settings", label: "Open settings" },
	"app.toggle-keybindings": {
		id: "app.toggle-keybindings",
		label: "Toggle keybindings dialog",
	},
	"explorer.focus-address": {
		id: "explorer.focus-address",
		label: "Focus address bar",
	},
	"explorer.open-clipboard": {
		id: "explorer.open-clipboard",
		label: "Open clipboard",
	},
	"explorer.focus-favorites": {
		id: "explorer.focus-favorites",
		label: "Focus favorites",
	},
	"explorer.focus-items": {
		id: "explorer.focus-items",
		label: "Focus explorer items",
	},
	"explorer.favorite-select-next": {
		id: "explorer.favorite-select-next",
		label: "Next favorite",
	},
	"explorer.favorite-select-previous": {
		id: "explorer.favorite-select-previous",
		label: "Previous favorite",
	},
	"explorer.new-database": {
		id: "explorer.new-database",
		label: "New database",
	},
	"explorer.new-pgn-database": {
		id: "explorer.new-pgn-database",
		label: "New PGN database",
	},
	"explorer.new-folder": { id: "explorer.new-folder", label: "New folder" },
	"explorer.delete": {
		id: "explorer.delete",
		label: "Delete selected items",
	},
	"explorer.rename": { id: "explorer.rename", label: "Rename item" },
	"explorer.refresh": { id: "explorer.refresh", label: "Refresh" },
	"explorer.open-new-window": {
		id: "explorer.open-new-window",
		label: "Open in new window",
	},
	"explorer.purge-deleted": {
		id: "explorer.purge-deleted",
		label: "Remove deleted games",
	},
	"explorer.toggle-favorite": {
		id: "explorer.toggle-favorite",
		label: "Toggle favorite",
	},
	"explorer.open-properties": {
		id: "explorer.open-properties",
		label: "Open properties",
	},
	"explorer.import-confirm": {
		id: "explorer.import-confirm",
		label: "Confirm import",
	},
	"explorer.import-cancel": {
		id: "explorer.import-cancel",
		label: "Cancel import",
	},
	"explorer.import-abort": {
		id: "explorer.import-abort",
		label: "Abort import",
	},
	"explorer.sort-by-name": {
		id: "explorer.sort-by-name",
		label: "Sort by name",
	},
	"explorer.sort-by-type": {
		id: "explorer.sort-by-type",
		label: "Sort by type",
	},
	"explorer.sort-by-size": {
		id: "explorer.sort-by-size",
		label: "Sort by file size",
	},
	"explorer.sort-by-mtime": {
		id: "explorer.sort-by-mtime",
		label: "Sort by date modified",
	},
	"explorer.sort-ascending": {
		id: "explorer.sort-ascending",
		label: "Sort ascending",
	},
	"explorer.sort-descending": {
		id: "explorer.sort-descending",
		label: "Sort descending",
	},
	"explorer.extend-selection-down": {
		id: "explorer.extend-selection-down",
		label: "Extend selection down",
	},
	"explorer.extend-selection-up": {
		id: "explorer.extend-selection-up",
		label: "Extend selection up",
	},
	"db.focus-games": { id: "db.focus-games", label: "Focus game list" },
	"db.toggle-filter": { id: "db.toggle-filter", label: "Toggle game filter" },
	"db.clear-filter": { id: "db.clear-filter", label: "Clear game filter" },
	"db.append-to-app-clipboard": {
		id: "db.append-to-app-clipboard",
		label: "Append to app clipboard",
	},
	"db.delete-games": { id: "db.delete-games", label: "Delete selected games" },
	"db.import": { id: "db.import", label: "Import databases" },
	"db.export-selection": {
		id: "db.export-selection",
		label: "Export selection",
	},
	"db.open-properties": {
		id: "db.open-properties",
		label: "Open database properties",
	},
	"clipboard.move-games": {
		id: "clipboard.move-games",
		label: "Move to other clipboard",
	},
	"clipboard.clear-app-clipboard": {
		id: "clipboard.clear-app-clipboard",
		label: "Clear app clipboard",
	},
	"clipboard.delete-games": {
		id: "clipboard.delete-games",
		label: "Delete selected games",
	},
	"dialog.confirm": { id: "dialog.confirm", label: "Confirm dialog" },
	"dialog.cancel": { id: "dialog.cancel", label: "Cancel dialog" },
	"dialog.discard": { id: "dialog.discard", label: "Discard changes" },
} as const satisfies Record<string, ActionDef>;

export const confirmMessages: Partial<Record<ActionId, string>> = {
	"game.paste": "Paste from clipboard?",
	"table.delete": "Delete selected rows?",
	"table.paste": "Paste rows from clipboard?",
};

export interface SelectionContext {
	key: string | number;
	index: number;
	shiftKey: boolean;
	ctrlKey: boolean;
	metaKey: boolean;
}

export interface MovePathContext {
	path: number[];
}

export interface UserMoveContext {
	from: string;
	to: string;
	promotion?: string;
}

export interface PromotionContext {
	role: "queen" | "rook" | "bishop" | "knight";
}

export interface DrawingChangeContext {
	shapes: unknown;
}

export interface VariationSelectionContext {
	index: number;
}

interface Registration {
	id: ActionId;
	when?: (event: KeyboardEvent | Event) => boolean;
	run: (context?: unknown) => void;
	preventDefault?: boolean;
	/** Fire even while the event target is an editable element. */
	allowInEditable?: boolean;
}

export interface ConfirmRequest {
	actionId: ActionId;
	message: string;
	onConfirm: () => void;
}

interface Actions {
	register: (registration: Registration) => () => void;
	dispatchAction: (id: ActionId, context?: unknown, event?: Event) => void;
	registeredActions: Accessor<ActionId[]>;
	pendingConfirm: Accessor<ConfirmRequest | null>;
	confirm: () => void;
	cancel: () => void;
}

const ActionsContext = createContext<Actions>();

function normalizedKey(key: string): string {
	if (key === "Plus") return "+";
	if (key === "Equals") return "=";
	if (key === "Minus") return "-";
	if (key === " ") return "Space";
	if (key.length === 1) return key.toUpperCase();
	return key;
}

export function normalizeTrigger(event: KeyboardEvent): string | null {
	if (
		event.isComposing ||
		["Control", "Alt", "Shift", "Meta"].includes(event.key)
	)
		return null;
	const parts: string[] = [];
	if (event.ctrlKey) parts.push("Ctrl");
	if (event.altKey) parts.push("Alt");
	if (event.shiftKey) parts.push("Shift");
	if (event.metaKey) parts.push("Meta");
	parts.push(normalizedKey(event.key));
	return parts.join("+");
}

function isEditableTarget(target: EventTarget | null): boolean {
	if (!(target instanceof HTMLElement)) return false;
	if (target.isContentEditable) return true;
	return ["INPUT", "TEXTAREA", "SELECT"].includes(target.tagName);
}

function normalizeBinding(binding: string): string {
	const primary = navigator.platform.toLowerCase().includes("mac")
		? "Meta"
		: "Ctrl";
	const parts = binding
		.split("+")
		.map((part) => (part === "Primary" ? primary : part));
	const key = parts.pop() ?? "";
	const modifiers = ["Ctrl", "Alt", "Shift", "Meta"].filter((modifier) =>
		parts.includes(modifier),
	);
	return [...modifiers, normalizedKey(key)].join("+");
}

export function ActionProvider(props: {
	keybindings: Accessor<Record<string, string[]> | null | undefined>;
	children: JSX.Element;
}) {
	const registrations = new Set<Registration>();
	let triggerMap = new Map<string, ActionId[]>();
	const [pendingConfirm, setPendingConfirm] =
		createSignal<ConfirmRequest | null>(null);
	const [registrationVersion, setRegistrationVersion] = createSignal(0);

	createEffect(() => {
		const overrides = props.keybindings() ?? {};
		const next = new Map<string, ActionId[]>();
		for (const id of Object.keys(actionRegistry) as ActionId[]) {
			for (const binding of overrides[id] ?? []) {
				const trigger = normalizeBinding(binding);
				next.set(trigger, [...(next.get(trigger) ?? []), id]);
			}
		}
		triggerMap = next;
	});

	const register = (registration: Registration) => {
		registrations.add(registration);
		setRegistrationVersion((version) => version + 1);
		return () => {
			registrations.delete(registration);
			setRegistrationVersion((version) => version + 1);
		};
	};

	const registeredActions = (): ActionId[] => {
		registrationVersion();
		const present = new Set<ActionId>();
		for (const registration of registrations) present.add(registration.id);
		return (Object.keys(actionRegistry) as ActionId[]).filter((id) =>
			present.has(id),
		);
	};

	const dispatchAction = (id: ActionId, context?: unknown, event?: Event) => {
		const message = confirmMessages[id];
		if (message) {
			setPendingConfirm({
				actionId: id,
				message,
				onConfirm: () => {
					for (const reg of registrations) {
						if (reg.id !== id) continue;
						if (event && reg.when && !reg.when(event)) continue;
						reg.run(context);
					}
				},
			});
			return;
		}
		for (const reg of registrations) {
			if (reg.id !== id) continue;
			if (event && reg.when && !reg.when(event)) continue;
			reg.run(context);
		}
	};

	const confirm = () => {
		const pending = pendingConfirm();
		if (!pending) return;
		pending.onConfirm();
		setPendingConfirm(null);
	};

	const cancel = () => {
		setPendingConfirm(null);
	};

	onMount(() => {
		const handleKeyDown = (event: KeyboardEvent) => {
			const trigger = normalizeTrigger(event);
			if (!trigger) return;
			const editable = isEditableTarget(event.target);
			let handled = false;
			for (const id of triggerMap.get(trigger) ?? []) {
				for (const registration of registrations) {
					if (
						registration.id !== id ||
						(editable && !registration.allowInEditable) ||
						(registration.when && !registration.when(event))
					)
						continue;
					const message = confirmMessages[id];
					if (message) {
						setPendingConfirm({
							actionId: id,
							message,
							onConfirm: () => registration.run(),
						});
					} else {
						registration.run();
					}
					handled ||= registration.preventDefault ?? true;
				}
			}
			if (handled) event.preventDefault();
		};
		window.addEventListener("keydown", handleKeyDown);
		onCleanup(() => window.removeEventListener("keydown", handleKeyDown));
	});

	return (
		<ActionsContext.Provider
			value={{
				register,
				dispatchAction,
				registeredActions,
				pendingConfirm,
				confirm,
				cancel,
			}}
		>
			{props.children}
		</ActionsContext.Provider>
	);
}

export function useAction(registration: Registration): void {
	const actions = useContext(ActionsContext);
	if (!actions)
		throw new Error("useAction must be used within an ActionProvider");
	onMount(() => onCleanup(actions.register(registration)));
}

export function useRegisteredActions(): Accessor<ActionId[]> {
	const actions = useContext(ActionsContext);
	if (!actions)
		throw new Error(
			"useRegisteredActions must be used within an ActionProvider",
		);
	return actions.registeredActions;
}

export function useDispatch(): (
	id: ActionId,
	context?: unknown,
	event?: Event,
) => void {
	const actions = useContext(ActionsContext);
	if (!actions)
		throw new Error("useDispatch must be used within an ActionProvider");
	return actions.dispatchAction;
}

export function useConfirmDialog(): {
	pendingConfirm: Accessor<ConfirmRequest | null>;
	confirm: () => void;
	cancel: () => void;
} {
	const actions = useContext(ActionsContext);
	if (!actions)
		throw new Error("useConfirmDialog must be used within an ActionProvider");
	return {
		pendingConfirm: actions.pendingConfirm,
		confirm: actions.confirm,
		cancel: actions.cancel,
	};
}

export function useDialogActions(handlers: {
	confirm?: () => void;
	cancel?: () => void;
}): void {
	if (handlers.confirm)
		useAction({ id: "dialog.confirm", run: handlers.confirm });
	if (handlers.cancel) useAction({ id: "dialog.cancel", run: handlers.cancel });
}
