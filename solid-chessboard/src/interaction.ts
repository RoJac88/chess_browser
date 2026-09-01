import { createEffect, createSignal, onCleanup, untrack } from "solid-js";
import { animateMove, effectiveAnimDuration } from "./anim";
import { type BoardState, isPromotion } from "./boardState";
import type { ConfigStore } from "./configStore";
import { createDrawable, type DrawCurrent } from "./drawable";
import { createHeumas } from "./heumas";
import { fileOf, rankOf, squareTransform } from "./squares";
import type {
	BoardConfig,
	DrawShape,
	MoveMetadata,
	Piece,
	Square,
} from "./types";

export interface DragState {
	orig: Square;
	piece: Piece;
	/** True once the pointer moved more than `draggable.distance`. */
	started: boolean;
	startX: number;
	startY: number;
	/** Current pointer position (client coordinates). */
	x: number;
	y: number;
	/** Square currently under the pointer, for the drag-over highlight. */
	over: Square | undefined;
	bounds: { left: number; top: number; width: number; height: number };
}

/** Imperative API handle handed to the host via the `ref` prop. */
export interface BoardApi {
	/** Applies a config patch imperatively; the next reactive props update wins. */
	set(config: BoardConfig): void;
	/**
	 * FEN of the board's current (optimistic) piece placement. Only the
	 * piece-placement field is meaningful — turn, castling and counters are
	 * host-owned (chessground `getFen` parity).
	 */
	getFen(): string;
	/** Applies and animates a programmatic move; `promotion` swaps the piece role. */
	move(
		orig: Square,
		dest: Square,
		promotion?: "queen" | "rook" | "bishop" | "knight",
	): void;
	/** Advances the heumas suggestion cycle (touch devices have no right-click). */
	cycleNext(): void;
	/** Cancels any in-progress gesture: heumas preview, selection, drag. */
	cancelMove(): void;
	/**
	 * Re-syncs the board to the current `config.fen` and discards any
	 * optimistic drift, selection or in-progress gesture (chessground
	 * `api.set({ fen })` parity for "restore the position" flows).
	 */
	reset(): void;
}

export interface Interaction {
	selected: () => Square | undefined;
	drag: () => DragState | undefined;
	/** Origin square of the running drag, for the ghost piece (undefined when none). */
	ghostSquare: () => Square | undefined;
	/** Legal destination currently under the pointer during a drag. */
	dragOverDest: () => Square | undefined;
	/** Whether `sq` is a highlighted destination of the current selection. */
	showDest: (sq: Square) => boolean;
	pieceTransform: (sq: Square) => string;
	isDragging: (sq: Square) => boolean;
	/** Heumas HOLD_PREVIEW: proposed/confirmed destination square. */
	heumasPreviewDest: () => Square | undefined;
	/** Heumas HOLD_PREVIEW: suggested source piece square (square queries). */
	heumasPreviewSource: () => Square | undefined;
	/** Heumas HOLD_PREVIEW: pressed piece square, visually lifted (piece queries). */
	heumasLiftedSquare: () => Square | undefined;
	/** Drawable render list (host shapes + locally drawn until the host echo). */
	drawableShapes: () => DrawShape[];
	/** Drawable in-progress gesture (live preview). */
	drawableCurrent: () => DrawCurrent | undefined;
	cycleNext: () => void;
	cancelMove: () => void;
	onPointerDown: (e: PointerEvent) => void;
	onContextMenu: (e: MouseEvent) => void;
}

/**
 * Input handling for both modes. Move execution is shared
 * (`boardState.applyUserMove`); only the pointer interpretation differs:
 * cg mode implements chessground-style selection/drag, heumas mode runs the
 * Phase 6 state machine.
 *
 * Moves are applied optimistically to the piece map and emitted as intents —
 * the host owns the rules and syncs `config.fen` back.
 */
export function createInteraction(
	config: ConfigStore,
	state: BoardState,
	boardEl: () => HTMLElement | undefined,
): Interaction {
	const [drag, setDrag] = createSignal<DragState | undefined>(undefined);

	/** Every selection change emits `events.select` (undefined = deselect). */
	const setSelection = (sq: Square | undefined): void => {
		state.setSelected(sq);
		config.events?.select?.(sq);
	};

	const isDest = (orig: Square, dest: Square): boolean => {
		if (config.movable.free) return orig !== dest;
		return config.movable.dests?.get(orig)?.includes(dest) ?? false;
	};

	const isMovablePiece = (piece: Piece | undefined): boolean => {
		if (!piece) return false;
		if (config.movable.free) return true;
		const color = config.movable.color;
		return color === "both" || piece.color === color;
	};

	/** Square-query classification: at least one mover piece can reach `sq`. */
	const isReachableDest = (sq: Square): boolean => {
		if (config.movable.free) return false; // free mode has no dests map
		for (const destsFor of config.movable.dests?.values() ?? []) {
			if (destsFor.includes(sq)) return true;
		}
		return false;
	};

	const metadata = (captured?: Piece): MoveMetadata => ({
		premove: false,
		predrop: false,
		captured,
	});

	const userMove = (orig: Square, dest: Square, animate: boolean): void => {
		const piece = state.pieces[orig];
		if (!piece || !isDest(orig, dest)) return;
		const { captured, movedId } = state.applyUserMove(
			orig,
			dest,
			config.autoCastle,
			animate,
		);
		setSelection(undefined);
		if (isPromotion(piece, dest)) {
			config.events?.promotion?.(orig, dest);
		} else {
			const meta = metadata(captured);
			config.events?.move?.(orig, dest, meta);
			config.movable.events?.after?.(orig, dest, meta);
		}
		config.events?.change?.();
		if (animate && movedId !== undefined) {
			const duration = effectiveAnimDuration(config.animation);
			if (duration > 0) {
				const orientation = config.orientation;
				queueMicrotask(() => {
					const el = state.pieceEls.get(movedId);
					if (el) animateMove(el, orig, dest, orientation, duration);
				});
			}
		}
	};

	const selectSquare = (sq: Square): void => {
		if (!config.selectable.enabled) return;
		const sel = state.selected();
		if (sel !== undefined && sel !== sq && isDest(sel, sq)) {
			userMove(sel, sq, true);
			return;
		}
		const piece = state.pieces[sq];
		if (piece && isMovablePiece(piece)) {
			const next = sel === sq ? undefined : sq;
			setSelection(next);
			return;
		}
		setSelection(undefined);
	};

	const bounds = () =>
		boardEl()?.getBoundingClientRect() ?? {
			left: 0,
			top: 0,
			width: 0,
			height: 0,
		};

	const squareFromEvent = (e: PointerEvent): Square | undefined =>
		(e.target as Element | null)
			?.closest?.("[data-square]")
			?.getAttribute("data-square") ?? undefined;

	const squareAtPoint = (x: number, y: number): Square | undefined =>
		document
			.elementFromPoint(x, y)
			?.closest?.("[data-square]")
			?.getAttribute("data-square") ?? undefined;

	let heumas: ReturnType<typeof createHeumas>;
	const drawable = createDrawable(config, {
		enabled: () =>
			!config.viewOnly &&
			(config.drawable?.enabled ?? false) &&
			(config.inputMode !== "heumas" || heumas.phase() === "idle"),
		squareFromEvent,
		squareAtPoint,
	});

	const removeWindowListeners = (): void => {
		window.removeEventListener("pointermove", onPointerMove);
		window.removeEventListener("pointerup", onPointerUp);
		window.removeEventListener("pointercancel", onPointerCancel);
	};

	const onPointerMove = (e: PointerEvent): void => {
		const d = drag();
		if (!d) return;
		const distance = config.draggable.distance;
		let started = d.started;
		if (!started) {
			const dx = e.clientX - d.startX;
			const dy = e.clientY - d.startY;
			if (dx * dx + dy * dy < distance * distance) return;
			started = true;
		}
		setDrag({
			...d,
			started,
			x: e.clientX,
			y: e.clientY,
			over: squareAtPoint(e.clientX, e.clientY),
		});
	};

	const onPointerUp = (e: PointerEvent): void => {
		const d = drag();
		removeWindowListeners();
		setDrag(undefined);
		if (!d?.started) return; // plain click: selection was handled on pointer down
		const orig = d.orig;
		const dest = squareAtPoint(e.clientX, e.clientY);
		if (!dest) {
			if (config.draggable.deleteOnDropOff) deletePiece(orig);
			return; // otherwise revert: the piece never left its square in the store
		}
		if (dest === orig) return;
		userMove(orig, dest, false);
	};

	const onPointerCancel = (): void => {
		removeWindowListeners();
		setDrag(undefined);
	};

	const startDrag = (
		sq: Square,
		piece: Piece,
		e: PointerEvent,
		started = false,
	): void => {
		if (drag() || !config.draggable.enabled) return;
		setDrag({
			orig: sq,
			piece,
			started,
			startX: e.clientX,
			startY: e.clientY,
			x: e.clientX,
			y: e.clientY,
			over: undefined,
			bounds: bounds(),
		});
		window.addEventListener("pointermove", onPointerMove);
		window.addEventListener("pointerup", onPointerUp);
		window.addEventListener("pointercancel", onPointerCancel);
	};

	const deletePiece = (sq: Square): void => {
		state.applyDropOff(sq);
		setSelection(undefined);
		config.events?.change?.();
	};

	heumas = createHeumas(config, state, {
		isMovablePiece,
		isDest,
		isReachableDest,
		squareFromEvent,
		squareAtPoint,
		startDragFrom: (sq, e) => {
			if (drag() || !config.draggable.enabled) return false;
			const piece = state.pieces[sq];
			if (!piece || !isMovablePiece(piece)) return false;
			// The pointer already moved past the distance threshold.
			startDrag(sq, piece, e, true);
			return true;
		},
		clearSelection: () => setSelection(undefined),
	});

	const onPointerDown = (e: PointerEvent): void => {
		if (config.inputMode === "heumas") {
			// Right-click shares the button between mode: it draws while idle
			// and cycles suggestions during a hold-preview.
			if (e.button === 2 && heumas.phase() === "idle") {
				drawable.onPointerDown(e);
				return;
			}
			heumas.onPointerDown(e);
			return;
		}
		if (config.inputMode !== "cg") return;
		if (e.button === 2) {
			drawable.onPointerDown(e);
			return;
		}
		if (config.viewOnly || e.button !== 0) return;
		if (drag()) return;
		const sq = squareFromEvent(e);
		if (sq === undefined) {
			setSelection(undefined);
			return;
		}
		const piece = state.pieces[sq];
		selectSquare(sq);
		if (piece && isMovablePiece(piece)) startDrag(sq, piece, e);
		e.preventDefault();
	};

	const onContextMenu = (e: MouseEvent): void => {
		if (config.inputMode === "heumas") {
			if (heumas.phase() === "hold-preview") {
				// Right-click cycles suggestions; the native menu never shows.
				heumas.onContextMenu(e);
				return;
			}
			if (!config.viewOnly && (config.drawable?.enabled ?? false)) {
				// Drawing owns the right button while idle (parity with cg).
				// Suppressing the native menu also guarantees `pointerup`
				// fires so the draw gesture completes.
				e.preventDefault();
				return;
			}
			heumas.onContextMenu(e);
			return;
		}
		if (
			!config.viewOnly &&
			(config.drawable?.enabled ?? false) &&
			config.inputMode === "cg"
		) {
			// Drawing owns the right button (chessground parity).
			e.preventDefault();
			return;
		}
		if (config.disableContextMenu) e.preventDefault();
	};

	const onKeyDown = (e: KeyboardEvent): void => {
		if (e.key !== "Escape") return;
		if (config.inputMode === "heumas") {
			heumas.onKeyDown(e);
			return;
		}
		if (config.viewOnly) return;
		if (state.selected() !== undefined) setSelection(undefined);
	};

	const cancelMove = (): void => {
		heumas.reset();
		drawable.reset();
		removeWindowListeners();
		setDrag(undefined);
		state.setSelected(undefined);
	};

	// Switching input modes discards any leftover gesture state.
	createEffect(() => {
		config.inputMode;
		untrack(() => {
			heumas.reset();
			drawable.reset();
			removeWindowListeners();
			setDrag(undefined);
			state.setSelected(undefined);
		});
	});

	// A position change mid-gesture invalidates heumas previews.
	createEffect(() => {
		config.fen;
		untrack(() => {
			heumas.reset();
		});
	});

	window.addEventListener("keydown", onKeyDown);
	onCleanup(() => window.removeEventListener("keydown", onKeyDown));
	onCleanup(removeWindowListeners);

	return {
		selected: state.selected,
		drag,
		ghostSquare: () => {
			const d = drag();
			if (d === undefined || !d.started || !config.draggable.showGhost) {
				return undefined;
			}
			return d.orig;
		},
		dragOverDest: () => {
			const d = drag();
			if (d === undefined || !d.started || d.over === undefined)
				return undefined;
			if (d.over === d.orig || !isDest(d.orig, d.over)) return undefined;
			return d.over;
		},
		showDest: (sq) => {
			// Free mode has no dests map; chessground shows no markers there.
			if (config.movable.free || !config.movable.showDests) return false;
			const sel = state.selected();
			return sel !== undefined && sel !== sq && isDest(sel, sq);
		},
		pieceTransform: (sq) => {
			const d = drag();
			if (d === undefined || !d.started || d.orig !== sq) {
				return squareTransform(config.orientation, fileOf(sq), rankOf(sq));
			}
			const half = d.bounds.width / 16;
			return `translate(${d.x - d.bounds.left - half}px, ${
				d.y - d.bounds.top - half
			}px)`;
		},
		isDragging: (sq) => {
			const d = drag();
			return d?.started === true && d.orig === sq;
		},
		heumasPreviewDest: heumas.previewDest,
		heumasPreviewSource: heumas.previewSource,
		heumasLiftedSquare: heumas.liftedSquare,
		drawableShapes: drawable.shapes,
		drawableCurrent: drawable.current,
		cycleNext: heumas.cycleNext,
		cancelMove,
		onPointerDown,
		onContextMenu,
	};
}
