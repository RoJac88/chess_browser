import { createEffect, createSignal, onCleanup, untrack } from "solid-js";
import type { BoardState } from "./boardState";
import { isPromotion } from "./boardState";
import type { ConfigStore } from "./configStore";
import { HEUMAS_HOLD_THRESHOLD_MS, HEUMAS_MAX_SUGGESTIONS } from "./defaults";
import type { HeumasQuery, HeumasSuggestion, Piece, Square } from "./types";

export interface HeumasDeps {
	isMovablePiece: (piece: Piece | undefined) => boolean;
	isDest: (orig: Square, dest: Square) => boolean;
	isReachableDest: (sq: Square) => boolean;
	squareFromEvent: (e: PointerEvent) => Square | undefined;
	squareAtPoint: (x: number, y: number) => Square | undefined;
	startDragFrom: (sq: Square, e: PointerEvent) => boolean;
	clearSelection: () => void;
}

export interface HeumasInput {
	phase: () => "idle" | "pressed" | "hold-preview";
	previewDest: () => Square | undefined;
	previewSource: () => Square | undefined;
	liftedSquare: () => Square | undefined;
	onPointerDown: (e: PointerEvent) => void;
	onContextMenu: (e: MouseEvent) => void;
	onKeyDown: (e: KeyboardEvent) => void;
	cycleNext: () => void;
	reset: () => void;
}

interface PressGesture {
	square: Square;
	startX: number;
	startY: number;
}

/**
 * Heumas input mode state machine: `IDLE → PRESSED → (TAP | HOLD_PREVIEW)`,
 * with drag always overriding an in-progress gesture.
 *
 * The component owns no chess rules: suggestions come from the host-provided
 * suggester and moves are applied optimistically as intents.
 */
export function createHeumas(
	config: ConfigStore,
	state: BoardState,
	deps: HeumasDeps,
): HeumasInput {
	const [phase, setPhase] = createSignal<"idle" | "pressed" | "hold-preview">(
		"idle",
	);
	const [query, setQuery] = createSignal<HeumasQuery | undefined>(undefined);
	const [suggestions, setSuggestions] = createSignal<HeumasSuggestion[]>([]);
	const [index, setIndex] = createSignal(0);
	const [press, setPress] = createSignal<PressGesture | undefined>(undefined);
	let holdTimer: ReturnType<typeof setTimeout> | undefined;

	const holdThreshold = (): number =>
		config.heumas?.holdThresholdMs ?? HEUMAS_HOLD_THRESHOLD_MS;

	const maxSuggestions = (): number =>
		config.heumas?.maxSuggestions ?? HEUMAS_MAX_SUGGESTIONS;

	const removeWindowListeners = (): void => {
		window.removeEventListener("pointermove", onPointerMove);
		window.removeEventListener("pointerup", onPointerUp);
		window.removeEventListener("pointercancel", onPointerCancel);
	};

	const reset = (): void => {
		if (holdTimer !== undefined) clearTimeout(holdTimer);
		holdTimer = undefined;
		removeWindowListeners();
		setPhase("idle");
		setQuery(undefined);
		setSuggestions([]);
		setIndex(0);
		setPress(undefined);
	};

	const fetchSuggestions = (): void => {
		const q = query();
		const suggest = config.heumas?.suggest;
		if (q === undefined || suggest === undefined) {
			setSuggestions([]);
			setIndex(0);
			return;
		}
		const result = suggest(q, {
			fen: config.fen,
			turnColor: config.turnColor,
		});
		setSuggestions(result.slice(0, maxSuggestions()));
		setIndex(0);
	};

	const onHoldTimeout = (): void => {
		holdTimer = undefined;
		if (phase() !== "pressed") return;
		fetchSuggestions();
		setPhase("hold-preview");
	};

	const playSuggestion = (at: number): boolean => {
		const q = query();
		const suggestion = suggestions()[at];
		if (q === undefined || suggestion === undefined) return false;
		const piece = state.pieces[suggestion.orig];
		if (!piece) return false; // position changed under the preview
		const { captured } = state.applyUserMove(
			suggestion.orig,
			suggestion.dest,
			config.autoCastle,
			true,
		);
		if (isPromotion(piece, suggestion.dest)) {
			config.events?.promotion?.(suggestion.orig, suggestion.dest);
		} else {
			// Same contract as cg user moves (interaction.userMove): both
			// events.move and movable.events.after fire for a played move.
			const meta = { premove: false, predrop: false, captured };
			config.events?.move?.(suggestion.orig, suggestion.dest, meta);
			config.movable.events?.after?.(suggestion.orig, suggestion.dest, meta);
		}
		config.events?.change?.();
		return true;
	};

	const onPointerMove = (e: PointerEvent): void => {
		const p = press();
		if (p === undefined) return;
		const distance = config.draggable.distance;
		const dx = e.clientX - p.startX;
		const dy = e.clientY - p.startY;
		if (dx * dx + dy * dy < distance * distance) return;
		// Drag always wins over heumas, from PRESSED or HOLD_PREVIEW alike.
		if (deps.startDragFrom(p.square, e)) {
			reset();
			return;
		}
		// No draggable piece at the pressed square (square query): the gesture
		// is discarded; plain cg behavior for an empty press is a deselect.
		deps.clearSelection();
		reset();
	};

	const onPointerUp = (): void => {
		const st = phase();
		const p = press();
		if (p === undefined) return;
		if (st === "pressed") {
			// Tap: suggest now and play the best suggestion instantly.
			fetchSuggestions();
			if (!playSuggestion(0)) deps.clearSelection();
		} else if (st === "hold-preview") {
			if (!playSuggestion(index())) deps.clearSelection();
		}
		reset();
	};

	const onPointerCancel = (): void => {
		removeWindowListeners();
		reset();
	};

	const classify = (sq: Square): HeumasQuery | undefined => {
		if (deps.isMovablePiece(state.pieces[sq])) {
			return { kind: "piece", square: sq };
		}
		if (deps.isReachableDest(sq)) return { kind: "square", square: sq };
		return undefined;
	};

	const onPointerDown = (e: PointerEvent): void => {
		if (e.button !== 0 || phase() !== "idle") return;
		const sq = deps.squareFromEvent(e);
		if (sq === undefined) return;
		const q = classify(sq);
		if (q === undefined) {
			// Unrelated press: same as clicking an unrelated square in cg mode.
			deps.clearSelection();
			return;
		}
		setQuery(q);
		setPress({ square: sq, startX: e.clientX, startY: e.clientY });
		setPhase("pressed");
		holdTimer = setTimeout(onHoldTimeout, holdThreshold());
		window.addEventListener("pointermove", onPointerMove);
		window.addEventListener("pointerup", onPointerUp);
		window.addEventListener("pointercancel", onPointerCancel);
		e.preventDefault();
	};

	const onContextMenu = (e: MouseEvent): void => {
		// Right-click is the cycling gesture; the native menu never shows.
		e.preventDefault();
		if (phase() !== "hold-preview") return;
		cycleNext();
	};

	const cycleNext = (): void => {
		const list = suggestions();
		if (phase() !== "hold-preview" || list.length === 0) return;
		setIndex((i) => (i + 1) % list.length);
	};

	const onKeyDown = (e: KeyboardEvent): void => {
		if (e.key !== "Escape") return;
		if (phase() === "idle") return;
		reset();
	};

	// Mode or position changes mid-gesture: discard leftovers immediately.
	createEffect(() => {
		config.inputMode;
		config.fen;
		untrack(() => {
			if (phase() !== "idle") reset();
		});
	});

	onCleanup(() => {
		if (holdTimer !== undefined) clearTimeout(holdTimer);
		removeWindowListeners();
	});

	return {
		phase,
		previewDest: () => {
			if (phase() !== "hold-preview") return undefined;
			const q = query();
			const s = suggestions()[index()];
			if (q === undefined || s === undefined) return undefined;
			return q.kind === "piece" ? s.dest : q.square;
		},
		previewSource: () => {
			if (phase() !== "hold-preview") return undefined;
			const q = query();
			const s = suggestions()[index()];
			if (q === undefined || s === undefined) return undefined;
			return q.kind === "square" ? s.orig : undefined;
		},
		liftedSquare: () => {
			if (phase() !== "hold-preview") return undefined;
			const q = query();
			if (q === undefined || q.kind !== "piece") return undefined;
			return suggestions()[index()] === undefined ? undefined : q.square;
		},
		onPointerDown,
		onContextMenu,
		onKeyDown,
		cycleNext,
		reset,
	};
}
