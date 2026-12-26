import { describe, expect, it } from "vitest";
import {
	bindingFromEvent,
	bindingKeys,
	bindingSearchTerms,
	bindingSpokenLabel,
	normalizeBinding,
	normalizeTrigger,
	sameShortcuts,
} from "./keybindings";

function key(
	value: string,
	modifiers: Partial<
		Pick<KeyboardEvent, "ctrlKey" | "altKey" | "shiftKey" | "metaKey">
	> = {},
): KeyboardEvent {
	return {
		key: value,
		isComposing: false,
		ctrlKey: false,
		altKey: false,
		shiftKey: false,
		metaKey: false,
		...modifiers,
	} as KeyboardEvent;
}

describe("normalizeBinding", () => {
	it("resolves Primary per platform and orders modifiers", () => {
		expect(normalizeBinding("Primary+Shift+Z", false)).toBe("Ctrl+Shift+Z");
		expect(normalizeBinding("Shift+Primary+Z", true)).toBe("Shift+Meta+Z");
		expect(normalizeBinding("Shift+Plus", false)).toBe("Shift++");
		expect(normalizeBinding("j", false)).toBe("J");
	});
});

describe("bindingFromEvent", () => {
	const presses: [KeyboardEvent, string][] = [
		[key("s", { ctrlKey: true }), "Primary+S"],
		[key("Z", { ctrlKey: true, shiftKey: true }), "Primary+Shift+Z"],
		[key("+", { shiftKey: true }), "Shift+Plus"],
		[key("-"), "Minus"],
		[key("="), "Equals"],
		[key(" "), "Space"],
		[key("ArrowUp", { altKey: true }), "Alt+ArrowUp"],
		[key("F5"), "F5"],
		[key(",", { ctrlKey: true }), "Primary+,"],
		[key("k", { metaKey: true }), "Meta+K"],
	];

	it("records config spelling with Primary for Ctrl", () => {
		for (const [event, binding] of presses)
			expect(bindingFromEvent(event, false)).toBe(binding);
	});

	it("records Cmd as Primary on macOS", () => {
		expect(bindingFromEvent(key("s", { metaKey: true }), true)).toBe(
			"Primary+S",
		);
		expect(bindingFromEvent(key("s", { ctrlKey: true }), true)).toBe("Ctrl+S");
	});

	it("round-trips to the trigger the press fires", () => {
		for (const mac of [false, true]) {
			for (const [event] of presses) {
				const binding = bindingFromEvent(event, mac);
				expect(binding && normalizeBinding(binding, mac)).toBe(
					normalizeTrigger(event),
				);
			}
		}
	});

	it("waits while only modifiers are held", () => {
		expect(bindingFromEvent(key("Control", { ctrlKey: true }), false)).toBe(
			null,
		);
		expect(bindingFromEvent(key("Shift", { shiftKey: true }), false)).toBe(
			null,
		);
		expect(
			bindingFromEvent({ ...key("a"), isComposing: true } as KeyboardEvent),
		).toBe(null);
	});
});

describe("labels", () => {
	it("shows key caps", () => {
		expect(bindingKeys("Primary+Shift+Z", false)).toEqual([
			"Ctrl",
			"Shift",
			"Z",
		]);
		expect(bindingKeys("Primary+Shift+Z", true)).toEqual(["Shift", "Cmd", "Z"]);
		expect(bindingKeys("Shift+Plus", false)).toEqual(["Shift", "+"]);
		expect(bindingKeys("ArrowUp", false)).toEqual(["↑"]);
	});

	it("speaks keys a screen reader would garble", () => {
		expect(bindingSpokenLabel("Alt+ArrowUp", false)).toBe("Alt+Up arrow");
		expect(bindingSpokenLabel("Minus", false)).toBe("Minus");
	});

	it("searches shown, spoken and config spellings", () => {
		expect(bindingSearchTerms("Primary+ArrowUp", false)).toEqual([
			"ctrl+↑",
			"ctrl+up arrow",
			"primary+arrowup",
		]);
	});
});

describe("sameShortcuts", () => {
	it("compares by trigger, ignoring order", () => {
		expect(
			sameShortcuts(
				["Primary+Shift+Z", "Primary+Y"],
				["Ctrl+Y", "Ctrl+Shift+Z"],
				false,
			),
		).toBe(true);
		expect(sameShortcuts(["F"], ["F", "G"], false)).toBe(false);
		expect(sameShortcuts([], [], false)).toBe(true);
	});
});
