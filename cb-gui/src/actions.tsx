import { createContext, createEffect, createSignal, onCleanup, onMount, useContext, type Accessor, type JSX } from "solid-js";

export type ActionId = keyof typeof actionRegistry;

export interface ActionDef {
	id: string;
	label: string;
	defaultBindings: string[];
}

export const actionRegistry = {
	"game.save": { id: "game.save", label: "Save game", defaultBindings: ["Primary+S"] },
	"game.copy": { id: "game.copy", label: "Copy game", defaultBindings: ["Primary+C"] },
	"game.paste": { id: "game.paste", label: "Paste game", defaultBindings: ["Primary+V"] },
	"game.undo": { id: "game.undo", label: "Undo", defaultBindings: ["Primary+Z"] },
	"game.redo": { id: "game.redo", label: "Redo", defaultBindings: ["Primary+Shift+Z", "Primary+Y"] },
	"game.play-pause": { id: "game.play-pause", label: "Play / Pause", defaultBindings: [] },
	"game.edit-metadata": { id: "game.edit-metadata", label: "Edit metadata", defaultBindings: [] },
	"game.clear-annotations": { id: "game.clear-annotations", label: "Clear annotations", defaultBindings: [] },
	"move.advance": { id: "move.advance", label: "Next move", defaultBindings: ["ArrowRight", "J"] },
	"move.advance-mainline": { id: "move.advance-mainline", label: "Next move (mainline only)", defaultBindings: [] },
	"move.back": { id: "move.back", label: "Previous move", defaultBindings: ["ArrowLeft", "K"] },
	"move.first": { id: "move.first", label: "First move", defaultBindings: ["ArrowUp"] },
	"move.last": { id: "move.last", label: "Last move", defaultBindings: ["ArrowDown"] },
	"move.insert": { id: "move.insert", label: "Insert move (prompt)", defaultBindings: [] },
	"move.insert-mainline": { id: "move.insert-mainline", label: "Insert move as mainline", defaultBindings: [] },
	"move.insert-variation": { id: "move.insert-variation", label: "Insert move as variation", defaultBindings: [] },
	"move.jump-to-ply": { id: "move.jump-to-ply", label: "Jump to move", defaultBindings: [] },
	"move.user-move": { id: "move.user-move", label: "Play board move", defaultBindings: [] },
	"move.promote-pawn": { id: "move.promote-pawn", label: "Promote pawn", defaultBindings: [] },
	"move.cancel-promotion": { id: "move.cancel-promotion", label: "Cancel promotion", defaultBindings: [] },
	"move.cancel-insert": { id: "move.cancel-insert", label: "Cancel move insertion", defaultBindings: [] },
	"game.dismiss-menus": { id: "game.dismiss-menus", label: "Close game menus", defaultBindings: ["Escape"] },
	"game.edit-comment": { id: "game.edit-comment", label: "Edit comment", defaultBindings: [] },
	"game.edit-annotations": { id: "game.edit-annotations", label: "Edit annotations", defaultBindings: [] },
	"game.remove-comment": { id: "game.remove-comment", label: "Remove comment", defaultBindings: [] },
	"game.remove-drawings": { id: "game.remove-drawings", label: "Remove drawings", defaultBindings: [] },
	"game.delete-variation": { id: "game.delete-variation", label: "Delete variation", defaultBindings: [] },
	"game.promote-variation": { id: "game.promote-variation", label: "Promote variation", defaultBindings: [] },
	"game.delete-from-here": { id: "game.delete-from-here", label: "Delete from here", defaultBindings: [] },
	"game.toggle-clocks-hidden": { id: "game.toggle-clocks-hidden", label: "Hide clocks", defaultBindings: [] },
	"game.toggle-clocks-seconds": { id: "game.toggle-clocks-seconds", label: "Show clock seconds", defaultBindings: [] },
	"game.toggle-clocks-fractional": { id: "game.toggle-clocks-fractional", label: "Show fractional seconds", defaultBindings: [] },
	"board.flip": { id: "board.flip", label: "Flip board", defaultBindings: [] },
	"board.toggle-drawings": { id: "board.toggle-drawings", label: "Toggle board drawings", defaultBindings: [] },
	"board.toggle-nav": { id: "board.toggle-nav", label: "Toggle navigation buttons", defaultBindings: ["N"] },
	"board.change-drawings": { id: "board.change-drawings", label: "Change board drawings", defaultBindings: [] },
	"board.open-settings": { id: "board.open-settings", label: "Open board settings", defaultBindings: [] },
	"engine.toggle": { id: "engine.toggle", label: "Toggle engine analysis", defaultBindings: [] },
	"engine.toggle-pause": { id: "engine.toggle-pause", label: "Pause or resume engine analysis", defaultBindings: [] },
	"engine.open-settings": { id: "engine.open-settings", label: "Open engine settings", defaultBindings: [] },
	"variation.select": { id: "variation.select", label: "Select variation", defaultBindings: [] },
	"variation.previous": { id: "variation.previous", label: "Previous variation", defaultBindings: ["ArrowUp", "K"] },
	"variation.next": { id: "variation.next", label: "Next variation", defaultBindings: ["ArrowDown", "J"] },
	"variation.confirm": { id: "variation.confirm", label: "Choose variation", defaultBindings: ["ArrowRight", "Enter"] },
	"variation.cancel": { id: "variation.cancel", label: "Cancel variation", defaultBindings: ["ArrowLeft"] },
	"move-edit.save": { id: "move-edit.save", label: "Save move edit", defaultBindings: ["Primary+Enter"] },
	"annotations.clear.confirm": { id: "annotations.clear.confirm", label: "Clear annotations", defaultBindings: ["Primary+Enter"] },
	"context-menu.dismiss": { id: "context-menu.dismiss", label: "Close context menu", defaultBindings: ["Escape"] },
	"board-filter.clear-palette": { id: "board-filter.clear-palette", label: "Clear board palette", defaultBindings: ["Escape"] },
	"explorer.select-next": { id: "explorer.select-next", label: "Next explorer item", defaultBindings: ["ArrowDown"] },
	"explorer.select-previous": { id: "explorer.select-previous", label: "Previous explorer item", defaultBindings: ["ArrowUp"] },
	"explorer.activate": { id: "explorer.activate", label: "Open explorer item", defaultBindings: ["Enter"] },
	"explorer.clear-selection": { id: "explorer.clear-selection", label: "Clear explorer selection", defaultBindings: ["Escape"] },
	"explorer.select-all": { id: "explorer.select-all", label: "Select all explorer items", defaultBindings: ["Primary+A"] },
	"table.select-row": { id: "table.select-row", label: "Select row", defaultBindings: [] },
	"table.range-select": { id: "table.range-select", label: "Range select rows", defaultBindings: [] },
	"table.toggle-select": { id: "table.toggle-select", label: "Toggle row selection", defaultBindings: [] },
	"table.select-next": { id: "table.select-next", label: "Next table row", defaultBindings: ["ArrowDown", "J"] },
	"table.select-previous": { id: "table.select-previous", label: "Previous table row", defaultBindings: ["ArrowUp", "K"] },
	"table.extend-selection-down": { id: "table.extend-selection-down", label: "Extend selection down", defaultBindings: ["Shift+J"] },
	"table.extend-selection-up": { id: "table.extend-selection-up", label: "Extend selection up", defaultBindings: ["Shift+K"] },
	"table.activate": { id: "table.activate", label: "Open table row", defaultBindings: ["Enter"] },
	"table.clear-selection": { id: "table.clear-selection", label: "Clear table selection", defaultBindings: ["Escape"] },
	"table.select-all": { id: "table.select-all", label: "Select all table rows", defaultBindings: ["Primary+A"] },
	"table.copy": { id: "table.copy", label: "Copy table rows", defaultBindings: ["Primary+C"] },
	"table.paste": { id: "table.paste", label: "Paste table rows", defaultBindings: ["Primary+V"] },
	"table.delete": { id: "table.delete", label: "Delete table rows", defaultBindings: ["Delete"] },
	"address.navigate": { id: "address.navigate", label: "Navigate address", defaultBindings: ["Enter"] },
	"entity-search.submit": { id: "entity-search.submit", label: "Submit entity search", defaultBindings: ["Enter"] },
	"name-dialog.submit": { id: "name-dialog.submit", label: "Submit name", defaultBindings: ["Enter"] },
	"db.toggle-filter": { id: "db.toggle-filter", label: "Toggle game filter", defaultBindings: [] },
	"db.clear-filter": { id: "db.clear-filter", label: "Clear game filter", defaultBindings: [] },
	"db.new-game": { id: "db.new-game", label: "New game", defaultBindings: [] },
	"db.open-game": { id: "db.open-game", label: "Open selected game", defaultBindings: [] },
	"db.copy-games": { id: "db.copy-games", label: "Copy selected games", defaultBindings: [] },
	"db.append-to-scratch": { id: "db.append-to-scratch", label: "Append to app scratch", defaultBindings: [] },
	"db.paste-games": { id: "db.paste-games", label: "Paste games", defaultBindings: [] },
	"db.delete-games": { id: "db.delete-games", label: "Delete selected games", defaultBindings: [] },
	"db.import-games": { id: "db.import-games", label: "Import games to database", defaultBindings: [] },
	"clipboard.open-game": { id: "clipboard.open-game", label: "Open selected game", defaultBindings: [] },
	"clipboard.new-game": { id: "clipboard.new-game", label: "New game", defaultBindings: [] },
	"clipboard.move-games": { id: "clipboard.move-games", label: "Move to other clipboard", defaultBindings: [] },
	"clipboard.clear-scratch": { id: "clipboard.clear-scratch", label: "Clear app scratch", defaultBindings: [] },
	"clipboard.delete-games": { id: "clipboard.delete-games", label: "Delete selected games", defaultBindings: [] },
	"dialog.confirm": { id: "dialog.confirm", label: "Confirm dialog", defaultBindings: [] },
	"dialog.cancel": { id: "dialog.cancel", label: "Cancel dialog", defaultBindings: [] },
	"dialog.discard": { id: "dialog.discard", label: "Discard changes", defaultBindings: [] },
} as const satisfies Record<string, ActionDef>;

export const confirmMessages: Partial<Record<ActionId, string>> = {
	"game.paste": "Paste game from clipboard?",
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
}

export interface ConfirmRequest {
	actionId: ActionId;
	message: string;
	onConfirm: () => void;
}

interface Actions {
	register: (registration: Registration) => () => void;
	dispatchAction: (id: ActionId, context?: unknown, event?: Event) => void;
	pendingConfirm: Accessor<ConfirmRequest | null>;
	confirm: () => void;
	cancel: () => void;
}

const ActionsContext = createContext<Actions>();

function normalizedKey(key: string): string {
	if (key.length === 1) return key.toUpperCase();
	return key;
}

export function normalizeTrigger(event: KeyboardEvent): string | null {
	if (event.isComposing || ["Control", "Alt", "Shift", "Meta"].includes(event.key)) return null;
	const parts: string[] = [];
	if (event.ctrlKey) parts.push("Ctrl");
	if (event.altKey) parts.push("Alt");
	if (event.shiftKey) parts.push("Shift");
	if (event.metaKey) parts.push("Meta");
	parts.push(normalizedKey(event.key));
	return parts.join("+");
}

function normalizeBinding(binding: string): string {
	const primary = navigator.platform.toLowerCase().includes("mac") ? "Meta" : "Ctrl";
	const parts = binding.split("+").map((part) => part === "Primary" ? primary : part);
	const key = parts.pop() ?? "";
	const modifiers = ["Ctrl", "Alt", "Shift", "Meta"].filter((modifier) => parts.includes(modifier));
	return [...modifiers, normalizedKey(key)].join("+");
}

export function ActionProvider(props: { keybindings: Accessor<Record<string, string[]> | null | undefined>; children: JSX.Element }) {
	const registrations = new Set<Registration>();
	let triggerMap = new Map<string, ActionId[]>();
	const [pendingConfirm, setPendingConfirm] = createSignal<ConfirmRequest | null>(null);

	createEffect(() => {
		const overrides = props.keybindings() ?? {};
		const next = new Map<string, ActionId[]>();
		for (const [id, def] of Object.entries(actionRegistry) as [ActionId, ActionDef][]) {
			for (const binding of overrides[id] ?? def.defaultBindings) {
				const trigger = normalizeBinding(binding);
				next.set(trigger, [...(next.get(trigger) ?? []), id]);
			}
		}
		triggerMap = next;
	});

	const register = (registration: Registration) => {
		registrations.add(registration);
		return () => registrations.delete(registration);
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
			let handled = false;
			for (const id of triggerMap.get(trigger) ?? []) {
				for (const registration of registrations) {
					if (registration.id !== id || (registration.when && !registration.when(event))) continue;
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

	return <ActionsContext.Provider value={{ register, dispatchAction, pendingConfirm, confirm, cancel }}>{props.children}</ActionsContext.Provider>;
}

export function useAction(registration: Registration): void {
	const actions = useContext(ActionsContext);
	if (!actions) throw new Error("useAction must be used within an ActionProvider");
	onMount(() => onCleanup(actions.register(registration)));
}

export function useDispatch(): (id: ActionId, context?: unknown, event?: Event) => void {
	const actions = useContext(ActionsContext);
	if (!actions) throw new Error("useDispatch must be used within an ActionProvider");
	return actions.dispatchAction;
}

export function useConfirmDialog(): { pendingConfirm: Accessor<ConfirmRequest | null>; confirm: () => void; cancel: () => void } {
	const actions = useContext(ActionsContext);
	if (!actions) throw new Error("useConfirmDialog must be used within an ActionProvider");
	return { pendingConfirm: actions.pendingConfirm, confirm: actions.confirm, cancel: actions.cancel };
}

export function useDialogActions(handlers: { confirm?: () => void; cancel?: () => void }): void {
	if (handlers.confirm) useAction({ id: "dialog.confirm", run: handlers.confirm });
	if (handlers.cancel) useAction({ id: "dialog.cancel", run: handlers.cancel });
}
