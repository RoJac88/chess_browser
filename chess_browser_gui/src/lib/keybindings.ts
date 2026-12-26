/**
 * Keybinding strings, as written in the `[keybindings]` table of
 * config.toml, and the key events they match.
 *
 * A binding is `+`-joined modifiers followed by one key, e.g.
 * `Primary+Shift+Z`. `Primary` is Ctrl, or Cmd on macOS, so one config
 * works on every platform. Because `+` is the separator, the `+`, `-` and
 * `=` keys are spelled `Plus`, `Minus` and `Equals`.
 *
 * A trigger is the canonical form a key event is matched by: platform
 * modifiers resolved and put in a fixed order (`Ctrl+Shift+Z`). Two
 * bindings are the same shortcut when their triggers are equal.
 */

export type Modifier = "Ctrl" | "Alt" | "Shift" | "Meta";

const MODIFIER_ORDER: readonly Modifier[] = ["Ctrl", "Alt", "Shift", "Meta"];

/** `event.key` values that are modifiers or lock keys, never a shortcut's
 * key. */
const NON_KEYS = new Set([
	"Control",
	"Alt",
	"AltGraph",
	"Shift",
	"Meta",
	"OS",
	"Super",
	"Hyper",
	"Fn",
	"CapsLock",
	"NumLock",
	"ScrollLock",
	"Dead",
	"Unidentified",
	"Process",
]);

/** Keys spelled out in a binding because they are, or look like, the
 * separator. */
const SPELLED_KEYS: Record<string, string> = {
	"+": "Plus",
	"-": "Minus",
	"=": "Equals",
	" ": "Space",
};

export function isMacPlatform(): boolean {
	return (
		typeof navigator !== "undefined" &&
		navigator.platform.toLowerCase().includes("mac")
	);
}

/** A key as triggers spell it: one character upper-cased, the spelled-out
 * keys as their character, and `Space` for the space bar. */
export function normalizedKey(key: string): string {
	if (key === "Plus") return "+";
	if (key === "Equals") return "=";
	if (key === "Minus") return "-";
	if (key === " ") return "Space";
	if (key.length === 1) return key.toUpperCase();
	return key;
}

/** The trigger a key event fires, or null for a lone modifier and while an
 * IME composes text. */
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

interface ParsedBinding {
	modifiers: Modifier[];
	/** In trigger spelling (see `normalizedKey`). */
	key: string;
}

function parseBinding(binding: string, mac: boolean): ParsedBinding {
	const primary: Modifier = mac ? "Meta" : "Ctrl";
	const parts = binding
		.split("+")
		.map((part) => (part === "Primary" ? primary : part));
	const key = parts.pop() ?? "";
	return {
		modifiers: MODIFIER_ORDER.filter((modifier) => parts.includes(modifier)),
		key: normalizedKey(key),
	};
}

/** The trigger a binding matches. */
export function normalizeBinding(
	binding: string,
	mac = isMacPlatform(),
): string {
	const { modifiers, key } = parseBinding(binding, mac);
	return [...modifiers, key].join("+");
}

/**
 * The binding a key press records, in config spelling, or null while only
 * modifiers are held. The platform's primary modifier is stored as
 * `Primary`, so `normalizeBinding` of the result is the event's trigger.
 */
export function bindingFromEvent(
	event: KeyboardEvent,
	mac = isMacPlatform(),
): string | null {
	if (event.isComposing || NON_KEYS.has(event.key)) return null;
	const parts: string[] = [];
	if (mac ? event.metaKey : event.ctrlKey) parts.push("Primary");
	if (mac && event.ctrlKey) parts.push("Ctrl");
	if (event.altKey) parts.push("Alt");
	if (event.shiftKey) parts.push("Shift");
	if (!mac && event.metaKey) parts.push("Meta");
	const key = event.key;
	parts.push(SPELLED_KEYS[key] ?? (key.length === 1 ? key.toUpperCase() : key));
	return parts.join("+");
}

/** The modifiers held during a key event, as `bindingKeys` labels them,
 * for showing a shortcut while it is being typed. */
export function heldModifiers(
	event: KeyboardEvent,
	mac = isMacPlatform(),
): string[] {
	const modifiers: Modifier[] = [];
	if (event.ctrlKey) modifiers.push("Ctrl");
	if (event.altKey) modifiers.push("Alt");
	if (event.shiftKey) modifiers.push("Shift");
	if (event.metaKey) modifiers.push("Meta");
	return modifiers.map((modifier) => modifierLabel(modifier, mac));
}

function modifierLabel(modifier: Modifier, mac: boolean): string {
	if (modifier === "Meta") return mac ? "Cmd" : "Super";
	if (modifier === "Alt") return mac ? "Option" : "Alt";
	return modifier;
}

const KEY_LABELS: Record<string, string> = {
	ArrowUp: "↑",
	ArrowDown: "↓",
	ArrowLeft: "←",
	ArrowRight: "→",
	Escape: "Esc",
	PageUp: "Page Up",
	PageDown: "Page Down",
};

const SPOKEN_KEYS: Record<string, string> = {
	ArrowUp: "Up arrow",
	ArrowDown: "Down arrow",
	ArrowLeft: "Left arrow",
	ArrowRight: "Right arrow",
	"+": "Plus",
	"-": "Minus",
	"=": "Equals",
	PageUp: "Page Up",
	PageDown: "Page Down",
};

/** The key caps of a binding, modifiers first in a fixed order:
 * `Primary+Shift+Z` → `["Ctrl", "Shift", "Z"]`. */
export function bindingKeys(binding: string, mac = isMacPlatform()): string[] {
	const { modifiers, key } = parseBinding(binding, mac);
	return [
		...modifiers.map((modifier) => modifierLabel(modifier, mac)),
		KEY_LABELS[key] ?? key,
	];
}

/** A binding as text a screen reader can say: `Ctrl+Shift+Up arrow`. */
export function bindingSpokenLabel(
	binding: string,
	mac = isMacPlatform(),
): string {
	const { modifiers, key } = parseBinding(binding, mac);
	return [
		...modifiers.map((modifier) => modifierLabel(modifier, mac)),
		SPOKEN_KEYS[key] ?? key,
	].join("+");
}

/** Lower-case strings a text search for this binding should hit: how it
 * is shown, how it is said, and how config.toml spells it. */
export function bindingSearchTerms(
	binding: string,
	mac = isMacPlatform(),
): string[] {
	return [
		bindingKeys(binding, mac).join("+"),
		bindingSpokenLabel(binding, mac),
		binding,
	].map((term) => term.toLowerCase());
}

/** Whether two binding lists hold the same shortcuts, in any order. */
export function sameShortcuts(
	a: readonly string[],
	b: readonly string[],
	mac = isMacPlatform(),
): boolean {
	const left = new Set(a.map((binding) => normalizeBinding(binding, mac)));
	const right = new Set(b.map((binding) => normalizeBinding(binding, mac)));
	return (
		left.size === right.size && [...left].every((trigger) => right.has(trigger))
	);
}
