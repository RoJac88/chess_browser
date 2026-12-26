import { type Accessor, createSignal, onCleanup } from "solid-js";
import { bindingFromEvent, heldModifiers } from "../../lib/keybindings";

export interface KeyCapture {
	/** Who is capturing (a row's slot, the search field), or null. */
	owner: Accessor<string | null>;
	/** Labels of the modifiers held so far. */
	held: Accessor<string[]>;
	/** Captures the next shortcut for `owner`; any capture in progress is
	 * cancelled first. A press on `anchor` (the button that started it)
	 * does not cancel, so its click handler can toggle the capture. */
	start: (
		owner: string,
		onBinding: (binding: string) => void,
		anchor?: HTMLElement,
	) => void;
	stop: () => void;
}

function isBareEscape(event: KeyboardEvent): boolean {
	return (
		event.key === "Escape" &&
		!event.ctrlKey &&
		!event.altKey &&
		!event.shiftKey &&
		!event.metaKey
	);
}

/**
 * Captures the next shortcut typed, ahead of everything else that listens
 * for keys: the window's own shortcuts (so pressing F records F instead of
 * flipping the board) and the dialog's Escape-to-close. A bare Escape
 * cancels, and so does Tab, which still moves focus; a click anywhere or
 * leaving the window cancels too.
 */
export function createKeyCapture(): KeyCapture {
	const [owner, setOwner] = createSignal<string | null>(null);
	const [held, setHeld] = createSignal<string[]>([]);
	let onBinding: ((binding: string) => void) | null = null;
	let anchor: HTMLElement | undefined;

	const handleKeyDown = (event: KeyboardEvent) => {
		if (event.key === "Tab") {
			stop();
			return;
		}
		event.preventDefault();
		event.stopImmediatePropagation();
		if (isBareEscape(event)) {
			stop();
			return;
		}
		const binding = bindingFromEvent(event);
		if (!binding) {
			setHeld(heldModifiers(event));
			return;
		}
		const done = onBinding;
		stop();
		done?.(binding);
	};

	const handleKeyUp = (event: KeyboardEvent) => {
		event.stopImmediatePropagation();
		setHeld(heldModifiers(event));
	};

	const listeners = [
		["keydown", handleKeyDown, true],
		["keyup", handleKeyUp, true],
		[
			"pointerdown",
			(event: PointerEvent) => {
				if (!anchor?.contains(event.target as Node)) stop();
			},
			true,
		],
		["blur", () => stop(), false],
	] as const;

	const stop = () => {
		if (owner() === null) return;
		for (const [type, listener, capture] of listeners)
			window.removeEventListener(type, listener as EventListener, capture);
		onBinding = null;
		anchor = undefined;
		setOwner(null);
		setHeld([]);
	};

	const start = (
		id: string,
		callback: (binding: string) => void,
		from?: HTMLElement,
	) => {
		stop();
		onBinding = callback;
		anchor = from;
		setOwner(id);
		for (const [type, listener, capture] of listeners)
			window.addEventListener(type, listener as EventListener, capture);
	};

	onCleanup(stop);
	return { owner, held, start, stop };
}
