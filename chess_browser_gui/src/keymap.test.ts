import { describe, expect, it } from "vitest";
// The defaults ship from Rust (`default_keybindings`); reading its source
// keeps one source of truth and catches a new default that conflicts.
import configSource from "../../chess_browser_core/src/config.rs?raw";
import { type ActionId, actionRegistry } from "./actions";
import {
	actionContext,
	actionLayerRank,
	contextsShareKeys,
	findConflicts,
	KEYMAP_GROUPS,
	POINTER_ACTIONS,
} from "./keymap";

function rustDefaults(): Record<string, string[]> {
	const defaults: Record<string, string[]> = {};
	for (const match of configSource.matchAll(
		/bind!\("([^"]+)" => \[([^\]]*)\]\);/g,
	)) {
		defaults[match[1]] = [...match[2].matchAll(/"([^"]*)"/g)].map(
			(key) => key[1],
		);
	}
	return defaults;
}

const ALL_ACTIONS = Object.keys(actionRegistry) as ActionId[];

describe("keymap groups", () => {
	it("place every bindable action in exactly one group", () => {
		const placed = KEYMAP_GROUPS.flatMap((group) =>
			group.sets.flatMap((set) => set.actions),
		);
		expect(new Set(placed).size).toBe(placed.length);
		const missing = ALL_ACTIONS.filter(
			(id) => !POINTER_ACTIONS.has(id) && !placed.includes(id),
		);
		expect(missing).toEqual([]);
		expect(placed.filter((id) => POINTER_ACTIONS.has(id))).toEqual([]);
	});

	it("read the Rust defaults", () => {
		const defaults = rustDefaults();
		expect(defaults["game.save"]).toEqual(["Primary+S"]);
		expect(defaults["move.advance"]).toEqual(["ArrowRight", "J"]);
		expect(defaults["game.clear-annotations"]).toEqual([]);
	});

	it("leave pointer actions without default keys", () => {
		const defaults = rustDefaults();
		for (const id of POINTER_ACTIONS) expect(defaults[id] ?? []).toEqual([]);
	});

	it("find no conflicts in the defaults", () => {
		const defaults = rustDefaults();
		expect([...findConflicts(defaults, false).keys()]).toEqual([]);
		expect([...findConflicts(defaults, true).keys()]).toEqual([]);
	});
});

describe("contextsShareKeys", () => {
	it("lets inner layers reuse keys of the window", () => {
		expect(contextsShareKeys("viewer", "variation-picker")).toBe(false);
		expect(contextsShareKeys("viewer", "game-list")).toBe(false);
		expect(actionLayerRank("variation.next")).toBeGreaterThan(
			actionLayerRank("move.advance"),
		);
		expect(actionLayerRank("table.select-next")).toBeGreaterThan(
			actionLayerRank("move.advance"),
		);
	});

	it("treats window-wide contexts of one window as live together", () => {
		expect(contextsShareKeys("viewer", "viewer")).toBe(true);
		expect(contextsShareKeys("global", "viewer")).toBe(true);
		expect(contextsShareKeys("global", "explorer")).toBe(true);
		expect(contextsShareKeys("explorer", "viewer")).toBe(false);
	});

	it("keeps focus regions and separate dialogs apart", () => {
		expect(contextsShareKeys("file-list", "favorites")).toBe(false);
		expect(contextsShareKeys("file-list", "file-list")).toBe(true);
		expect(contextsShareKeys("save-dialog", "comment-editor")).toBe(false);
		expect(contextsShareKeys("dialog", "save-dialog")).toBe(true);
	});
});

describe("findConflicts", () => {
	it("reports both actions of a shared key, by trigger", () => {
		const conflicts = findConflicts(
			{
				"board.flip": ["F"],
				"engine.toggle": ["L", "F"],
				"variation.next": ["F"],
				"explorer.refresh": ["F"],
			},
			false,
		);
		expect(conflicts.get("board.flip")?.get("F")).toEqual(["engine.toggle"]);
		expect(conflicts.get("engine.toggle")?.get("F")).toEqual(["board.flip"]);
		expect(conflicts.get("engine.toggle")?.has("L")).toBe(false);
		expect(conflicts.has("variation.next")).toBe(false);
		expect(conflicts.has("explorer.refresh")).toBe(false);
	});

	it("matches bindings by trigger, not by spelling", () => {
		const conflicts = findConflicts(
			{ "game.save": ["Primary+S"], "board.flip": ["Ctrl+S"] },
			false,
		);
		expect(conflicts.get("game.save")?.get("Ctrl+S")).toEqual(["board.flip"]);
		expect(
			findConflicts(
				{ "game.save": ["Primary+S"], "board.flip": ["Ctrl+S"] },
				true,
			).size,
		).toBe(0);
	});

	it("ignores ungrouped actions", () => {
		expect(actionContext("move.user-move")).toBeUndefined();
		const conflicts = findConflicts(
			{ "move.user-move": ["F"], "board.flip": ["F"] },
			false,
		);
		expect(conflicts.size).toBe(0);
	});
});
