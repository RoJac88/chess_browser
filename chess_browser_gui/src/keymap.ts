import type { ActionId } from "./actions";
import { isMacPlatform, normalizeBinding } from "./lib/keybindings";
import type { WindowKind } from "./windowKind";

/**
 * Where each action answers keys, and how the shortcut editor shows them.
 *
 * Every bindable action belongs to one context: the part of the app in
 * which its handler runs (the game viewer, the focused game list, the
 * variation picker…). Contexts sit on three layers, from the whole window
 * down to the innermost thing on top of it:
 *
 * - `window`: anywhere in the window (navigating moves, refreshing the
 *   file explorer).
 * - `focus`: while one region or field has focus (the file list, a game
 *   list, the address bar).
 * - `overlay`: while a picker, prompt, dialog or menu is open.
 *
 * When one key press matches actions on several layers, only the
 * innermost layer's actions run (`ActionProvider`), so the same key can
 * mean "next move" on the board and "next row" in a focused game list.
 * Two actions on one key therefore conflict only when they sit on the
 * same layer and can be live at once; see `contextsShareKeys`.
 */

export type KeyLayer = "window" | "focus" | "overlay";

const LAYER_RANK: Record<KeyLayer, number> = {
	window: 0,
	focus: 1,
	overlay: 2,
};

export interface KeyContext {
	/** Names the context on rows and in conflict messages. */
	label: string;
	windows: readonly WindowKind[];
	layer: KeyLayer;
	/** Live inside every dialog and menu, so it shares keys with all of
	 * them. */
	spansOverlays?: boolean;
}

const ALL_WINDOWS: readonly WindowKind[] = [
	"main",
	"database",
	"game",
	"crosstable",
];

export const KEY_CONTEXTS = {
	global: { label: "Every window", windows: ALL_WINDOWS, layer: "window" },
	explorer: { label: "File explorer", windows: ["main"], layer: "window" },
	"address-bar": { label: "Address bar", windows: ["main"], layer: "focus" },
	"file-list": { label: "File list", windows: ["main"], layer: "focus" },
	favorites: { label: "Favorites", windows: ["main"], layer: "focus" },
	database: { label: "Database", windows: ["database"], layer: "window" },
	"entity-search": {
		label: "Player and event search",
		windows: ["database"],
		layer: "focus",
	},
	"game-list": {
		label: "Game list",
		windows: ["database", "game"],
		layer: "focus",
	},
	viewer: { label: "Game viewer", windows: ["game"], layer: "window" },
	"variation-picker": {
		label: "Variation picker",
		windows: ["game"],
		layer: "overlay",
	},
	"move-prompt": {
		label: "New move prompt",
		windows: ["game"],
		layer: "overlay",
	},
	promotion: { label: "Promotion picker", windows: ["game"], layer: "overlay" },
	"paste-prompt": {
		label: "Paste prompt",
		windows: ["game"],
		layer: "overlay",
	},
	"comment-editor": {
		label: "Comment editor",
		windows: ["game"],
		layer: "overlay",
	},
	"save-dialog": {
		label: "Save game dialog",
		windows: ["game"],
		layer: "overlay",
	},
	"position-dialog": {
		label: "Set up position dialog",
		windows: ["game"],
		layer: "overlay",
	},
	"clear-annotations": {
		label: "Clear annotations dialog",
		windows: ["game"],
		layer: "overlay",
	},
	"board-filter": {
		label: "Board filter",
		windows: ["database"],
		layer: "overlay",
	},
	dialog: {
		label: "Any dialog",
		windows: ALL_WINDOWS,
		layer: "overlay",
		spansOverlays: true,
	},
	menu: { label: "Open menu", windows: ALL_WINDOWS, layer: "overlay" },
	"text-field": { label: "Text fields", windows: ALL_WINDOWS, layer: "focus" },
} as const satisfies Record<string, KeyContext>;

export type KeyContextId = keyof typeof KEY_CONTEXTS;

export interface KeymapSet {
	context: KeyContextId;
	actions: readonly ActionId[];
}

export interface KeymapGroup {
	id: string;
	label: string;
	/** Says where the keys work, for groups narrower than the window. */
	description?: string;
	/** Keys that are rarely changed (inside pickers and dialogs): the
	 * editor shows the group collapsed. */
	secondary?: boolean;
	sets: readonly KeymapSet[];
}

/** The editor's groups, in display order; within a group, actions keep
 * the order given here. */
export const KEYMAP_GROUPS: readonly KeymapGroup[] = [
	{
		id: "general",
		label: "General",
		sets: [
			{
				context: "global",
				actions: ["app.toggle-keybindings", "game.new-game"],
			},
			{ context: "explorer", actions: ["app.open-settings"] },
		],
	},
	{
		id: "moves",
		label: "Moves",
		sets: [
			{
				context: "viewer",
				actions: [
					"move.advance",
					"move.back",
					"move.first",
					"move.last",
					"move.advance-mainline",
					"game.play-pause",
					"game.previous",
					"game.next",
				],
			},
		],
	},
	{
		id: "game",
		label: "Game",
		sets: [
			{
				context: "viewer",
				actions: [
					"game.save",
					"game.edit-metadata",
					"game.copy",
					"game.paste",
					"game.undo",
					"game.redo",
					"game.set-position",
					"game.dismiss-menus",
				],
			},
		],
	},
	{
		id: "editing",
		label: "Editing",
		sets: [
			{
				context: "viewer",
				actions: [
					"move.insert-engine-move",
					"move.insert-engine-move-mainline",
					"move.insert-engine-move-variation",
					"game.edit-comment",
					"game.edit-initial-comment",
					"game.edit-annotations",
					"game.remove-comment",
					"game.remove-drawings",
					"game.clear-annotations",
					"game.promote-variation",
					"game.delete-variation",
					"game.delete-from-here",
				],
			},
		],
	},
	{
		id: "board",
		label: "Board and clocks",
		sets: [
			{
				context: "viewer",
				actions: [
					"board.flip",
					"board.toggle-drawings",
					"board.toggle-nav",
					"board.open-settings",
					"game.toggle-clocks-hidden",
					"game.toggle-clocks-seconds",
					"game.toggle-clocks-fractional",
				],
			},
		],
	},
	{
		id: "engine",
		label: "Engine",
		sets: [
			{
				context: "viewer",
				actions: [
					"engine.toggle",
					"engine.toggle-pause",
					"engine.enable",
					"engine.disable",
					"engine.increase-lines",
					"engine.decrease-lines",
					"engine.toggle-pane",
					"engine.open-pane",
					"engine.close-pane",
					"engine.open-settings",
					"game.analyze",
					"game.cancel-analysis",
				],
			},
		],
	},
	{
		id: "explorer",
		label: "File explorer",
		sets: [
			{
				context: "explorer",
				actions: [
					"explorer.focus-address",
					"explorer.focus-favorites",
					"explorer.focus-items",
					"explorer.open-clipboard",
					"explorer.go-up",
					"explorer.navigate-back",
					"explorer.refresh",
					"explorer.new-folder",
					"explorer.new-database",
					"explorer.new-pgn-database",
					"explorer.open-new-window",
					"explorer.open-properties",
					"explorer.toggle-favorite",
					"explorer.pin-folder",
					"explorer.unpin-folder",
					"explorer.purge-deleted",
				],
			},
			{ context: "address-bar", actions: ["address.navigate"] },
		],
	},
	{
		id: "file-list",
		label: "File list",
		description:
			"While the file list or favorites have focus; these keys take priority there.",
		sets: [
			{
				context: "file-list",
				actions: [
					"explorer.select-next",
					"explorer.select-previous",
					"explorer.extend-selection-down",
					"explorer.extend-selection-up",
					"explorer.select-all",
					"explorer.clear-selection",
					"explorer.activate",
					"explorer.rename",
					"explorer.delete",
				],
			},
			{
				context: "favorites",
				actions: [
					"explorer.favorite-select-next",
					"explorer.favorite-select-previous",
				],
			},
		],
	},
	{
		id: "sorting",
		label: "Sorting",
		sets: [
			{
				context: "explorer",
				actions: [
					"explorer.sort-by-name",
					"explorer.sort-by-type",
					"explorer.sort-by-size",
					"explorer.sort-by-mtime",
					"explorer.sort-ascending",
					"explorer.sort-descending",
				],
			},
		],
	},
	{
		id: "database",
		label: "Database",
		sets: [
			{
				context: "database",
				actions: [
					"db.focus-games",
					"db.toggle-filter",
					"db.clear-filter",
					"db.import",
					"db.export-selection",
					"db.open-crosstable",
					"db.append-to-app-clipboard",
					"db.analyze-games",
					"db.delete-games",
					"db.open-properties",
				],
			},
			{ context: "entity-search", actions: ["entity-search.submit"] },
		],
	},
	{
		id: "clipboard",
		label: "Clipboard",
		sets: [
			{
				context: "database",
				actions: [
					"clipboard.move-games",
					"clipboard.clear-app-clipboard",
					"clipboard.delete-games",
				],
			},
		],
	},
	{
		id: "game-list",
		label: "Game list",
		description: "While a game list has focus; these keys take priority there.",
		sets: [
			{
				context: "game-list",
				actions: [
					"table.select-next",
					"table.select-previous",
					"table.select-first",
					"table.select-last",
					"table.page-up",
					"table.page-down",
					"table.extend-selection-down",
					"table.extend-selection-up",
					"table.extend-selection-first",
					"table.extend-selection-last",
					"table.select-all",
					"table.clear-selection",
					"table.activate",
					"table.copy",
					"table.paste",
					"table.delete",
				],
			},
		],
	},
	{
		id: "dialogs",
		label: "Dialogs and prompts",
		description:
			"While a picker, prompt or dialog is open; these keys take priority there.",
		secondary: true,
		sets: [
			{
				context: "variation-picker",
				actions: [
					"variation.next",
					"variation.previous",
					"variation.confirm",
					"variation.cancel",
				],
			},
			{
				context: "move-prompt",
				actions: [
					"move.insert-mainline",
					"move.insert-variation",
					"move.cancel-insert",
				],
			},
			{ context: "promotion", actions: ["move.cancel-promotion"] },
			{
				context: "paste-prompt",
				actions: [
					"game.paste-as-mainline",
					"game.paste-as-variation",
					"game.cancel-paste",
				],
			},
			{ context: "comment-editor", actions: ["move-edit.save"] },
			{ context: "save-dialog", actions: ["game.save-confirm"] },
			{ context: "position-dialog", actions: ["game.set-position-confirm"] },
			{ context: "clear-annotations", actions: ["annotations.clear.confirm"] },
			{ context: "board-filter", actions: ["board-filter.clear-palette"] },
			{
				context: "dialog",
				actions: ["dialog.confirm", "dialog.cancel", "dialog.discard"],
			},
			{ context: "menu", actions: ["context-menu.dismiss"] },
			{ context: "text-field", actions: ["name-dialog.submit"] },
		],
	},
];

/**
 * Actions the pointer drives with a payload (the squares of a move, a
 * clicked row, a ply): a key press has nothing to give them, so they
 * cannot be bound and the editor leaves them out.
 */
export const POINTER_ACTIONS: ReadonlySet<ActionId> = new Set<ActionId>([
	"move.user-move",
	"move.insert",
	"move.promote-pawn",
	"move.jump-to-ply",
	"variation.select",
	"board.change-drawings",
	"table.select-row",
	"table.range-select",
	"table.toggle-select",
]);

const CONTEXT_OF: ReadonlyMap<ActionId, KeyContextId> = new Map(
	KEYMAP_GROUPS.flatMap((group) =>
		group.sets.flatMap((set) =>
			set.actions.map((id) => [id, set.context] as const),
		),
	),
);

export function actionContext(id: ActionId): KeyContextId | undefined {
	return CONTEXT_OF.get(id);
}

/** The precedence of an action's layer: of all the actions one key press
 * matches, only those of the highest rank run. */
export function actionLayerRank(id: ActionId): number {
	const context = CONTEXT_OF.get(id);
	return LAYER_RANK[context ? KEY_CONTEXTS[context].layer : "window"];
}

/** Whether the context's actions run in a window of this kind. */
export function contextInWindow(
	context: KeyContextId,
	window: WindowKind,
): boolean {
	const { windows }: KeyContext = KEY_CONTEXTS[context];
	return windows.includes(window);
}

/**
 * Whether one key press can run actions of both contexts, i.e. whether a
 * key bound in both is a conflict. They must share a window and a layer
 * (the innermost layer takes the key). Window-wide contexts are all live
 * together; focus contexts never are, since focus is in one place; and
 * of the overlays, only the generic dialog keys overlap the others.
 */
export function contextsShareKeys(a: KeyContextId, b: KeyContextId): boolean {
	const left: KeyContext = KEY_CONTEXTS[a];
	const right: KeyContext = KEY_CONTEXTS[b];
	if (!left.windows.some((window) => right.windows.includes(window)))
		return false;
	if (left.layer !== right.layer) return false;
	if (a === b || left.layer === "window") return true;
	if (left.layer === "overlay")
		return !!(left.spansOverlays || right.spansOverlays);
	return false;
}

/** For each action with a conflicting key: trigger → the other actions
 * that the same key press would also run. */
export type KeyConflicts = ReadonlyMap<
	ActionId,
	ReadonlyMap<string, ActionId[]>
>;

export function findConflicts(
	keybindings: Readonly<Record<string, readonly string[]>>,
	mac = isMacPlatform(),
): KeyConflicts {
	const byTrigger = new Map<string, ActionId[]>();
	for (const [id] of CONTEXT_OF) {
		const triggers = new Set(
			(keybindings[id] ?? []).map((binding) => normalizeBinding(binding, mac)),
		);
		for (const trigger of triggers)
			byTrigger.set(trigger, [...(byTrigger.get(trigger) ?? []), id]);
	}

	const conflicts = new Map<ActionId, Map<string, ActionId[]>>();
	for (const [trigger, ids] of byTrigger) {
		for (const id of ids) {
			const context = CONTEXT_OF.get(id) as KeyContextId;
			const others = ids.filter(
				(other) =>
					other !== id &&
					contextsShareKeys(context, CONTEXT_OF.get(other) as KeyContextId),
			);
			if (others.length === 0) continue;
			let byKey = conflicts.get(id);
			if (!byKey) {
				byKey = new Map();
				conflicts.set(id, byKey);
			}
			byKey.set(trigger, others);
		}
	}
	return conflicts;
}
