import {
	type Accessor,
	createEffect,
	createMemo,
	createSignal,
	onCleanup,
	type Setter,
	untrack,
} from "solid-js";
import {
	createStore,
	produce,
	reconcile,
	type Store,
	unwrap,
} from "solid-js/store";
import { animateMove, cancelAnimations, effectiveAnimDuration } from "./anim";
import type { ConfigStore } from "./configStore";
import { read as fenRead } from "./fen";
import { rankOf, SQUARES } from "./squares";
import type { Color, Piece, Role, Square } from "./types";

/** Render view of a piece with a stable identity across position changes. */
export interface PieceView {
	id: number;
	square: Square;
	piece: Piece;
}

/** A captured piece kept around briefly to fade out. */
export interface FadingPiece {
	id: number;
	square: Square;
	piece: Piece;
}

/** Animation intents produced when the position is replaced from outside. */
export interface MoveIntents {
	moved: Array<{ id: number; from: Square; to: Square }>;
	captured: FadingPiece[];
	added: Square[];
}

export interface AppliedMove {
	captured?: Piece;
	movedId?: number;
}

export interface BoardState {
	/** Authoritative logical square → piece map (interaction lookups, dests). */
	pieces: Store<Record<Square, Piece>>;
	/** Identity-stable render list keyed by piece id. */
	views: Store<PieceView[]>;
	/** Captured pieces currently fading out. */
	fading: Store<FadingPiece[]>;
	pieceEls: Map<number, HTMLElement>;
	/** Square of the checked king, resolved from `check` (boolean → turnColor). */
	checkSquare: () => Square | undefined;
	/** Currently selected square. */
	selected: Accessor<Square | undefined>;
	setSelected: Setter<Square | undefined>;
	/**
	 * Replaces the whole position from a FEN (programmatic update). Diffs
	 * against the current position to keep piece identities stable and returns
	 * animation intents. `fadeCaptures` keeps vanished pieces for the fade-out.
	 */
	setFromFen(
		fen: string,
		anim: { fadeCaptures: boolean; duration: number },
	): MoveIntents;
	/**
	 * Applies a move locally (optimistic), keeping piece identity. When
	 * `ghostCapture` is true, the captured piece ghosts out at half opacity
	 * beneath the capturer (click moves, programmatic moves); drag drops pass
	 * false to remove it instantly (chessground parity).
	 */
	applyUserMove(
		orig: Square,
		dest: Square,
		autoCastle: boolean,
		ghostCapture: boolean,
	): AppliedMove;
	/** Removes a piece (drag dropped off board with `deleteOnDropOff`). */
	applyDropOff(sq: Square): void;
	/** Applies and animates a programmatic move; `promo` swaps the piece role. */
	applyProgrammaticMove(from: Square, to: Square, promo?: Role): void;
}

/** True when the move is a pawn reaching its last rank (promotion needed). */
export function isPromotion(piece: Piece, dest: Square): boolean {
	return (
		piece.role === "pawn" && rankOf(dest) === (piece.color === "white" ? 7 : 0)
	);
}

/** Internal board state derived from the config store. */
export function createBoardState(config: ConfigStore): BoardState {
	const initialPieces = fenRead(config.fen);
	const [pieces, setPieces] = createStore<Record<Square, Piece>>(initialPieces);

	let nextId = 0;
	const initialViews: PieceView[] = [];
	for (const sq of SQUARES) {
		const piece = initialPieces[sq];
		if (piece) initialViews.push({ id: nextId++, square: sq, piece });
	}
	const [views, setViews] = createStore<PieceView[]>(initialViews);
	const [fading, setFading] = createStore<FadingPiece[]>([]);
	const pieceEls = new Map<number, HTMLElement>();

	const [selected, setSelected] = createSignal<Square | undefined>(undefined);

	const checkSquare = createMemo<Square | undefined>(() => {
		const check = config.check;
		const color: Color | undefined =
			typeof check === "boolean"
				? check
					? config.turnColor
					: undefined
				: check;
		if (!color) return undefined;
		for (const sq of SQUARES) {
			const piece = pieces[sq];
			if (piece && piece.role === "king" && piece.color === color) return sq;
		}
		return undefined;
	});

	const fadeTimers = new Map<number, ReturnType<typeof setTimeout>>();

	const removeFading = (id: number): void => {
		const timer = fadeTimers.get(id);
		if (timer !== undefined) clearTimeout(timer);
		fadeTimers.delete(id);
		setFading((list) => list.filter((f) => f.id !== id));
	};

	/**
	 * Position diff, chessground-style: unchanged squares keep their id;
	 * appeared squares are matched to a disappeared square with the same
	 * role+color (a move); leftovers are captures or fresh pieces.
	 */
	const setFromFen = (
		fen: string,
		anim: { fadeCaptures: boolean; duration: number },
	): MoveIntents => {
		const next = fenRead(fen);
		const prevList = unwrap(views);
		const idAt = new Map<Square, number>();
		const prevAt = new Map<Square, Piece>();
		for (const view of prevList) {
			idAt.set(view.square, view.id);
			prevAt.set(view.square, view.piece);
		}

		const newSquares = SQUARES.filter((sq) => next[sq] !== undefined);
		const matched = new Map<Square, number>();
		const takenPrev = new Set<Square>();
		const moved: MoveIntents["moved"] = [];
		const added: Square[] = [];

		for (const sq of newSquares) {
			const prev = prevAt.get(sq);
			const piece = next[sq]!;
			if (prev && prev.role === piece.role && prev.color === piece.color) {
				matched.set(sq, idAt.get(sq)!);
				takenPrev.add(sq);
			}
		}
		const remainingPrev = SQUARES.filter(
			(sq) => prevAt.has(sq) && !takenPrev.has(sq),
		);
		for (const sq of newSquares) {
			if (matched.has(sq)) continue;
			const piece = next[sq]!;
			const from = remainingPrev.find(
				(ps) =>
					!takenPrev.has(ps) &&
					prevAt.get(ps)!.role === piece.role &&
					prevAt.get(ps)!.color === piece.color,
			);
			if (from === undefined) continue;
			takenPrev.add(from);
			const id = idAt.get(from)!;
			matched.set(sq, id);
			moved.push({ id, from, to: sq });
		}
		for (const sq of newSquares) {
			if (matched.has(sq)) continue;
			matched.set(sq, nextId++);
			added.push(sq);
		}
		const captured: FadingPiece[] =
			anim.fadeCaptures && anim.duration > 0
				? SQUARES.filter((sq) => prevAt.has(sq) && !takenPrev.has(sq)).map(
						(sq) => ({
							id: idAt.get(sq)!,
							square: sq,
							// Snapshot the piece: the pieces-store reconcile mutates
							// these objects in place below.
							piece: { ...prevAt.get(sq)! },
						}),
					)
				: [];

		setPieces(reconcile(next));
		setViews(
			reconcile(
				SQUARES.filter((sq) => next[sq] !== undefined).map((sq) => ({
					id: matched.get(sq)!,
					square: sq,
					piece: next[sq]!,
				})),
				{ key: "id" },
			),
		);
		if (captured.length > 0) {
			setFading((list) => [...list, ...captured]);
			for (const f of captured) {
				fadeTimers.set(
					f.id,
					setTimeout(() => removeFading(f.id), anim.duration + 20),
				);
			}
		}
		return { moved, captured, added };
	};

	/** King moved two files: complete the castle by moving the rook. */
	const castleRookSquares = (
		piece: Piece,
		orig: Square,
		dest: Square,
	): { from: Square; to: Square } | undefined => {
		if (piece.role !== "king") return undefined;
		const rank = orig[1];
		if (rank !== "1" && rank !== "8") return undefined;
		if (orig[0] !== "e" || (dest[0] !== "g" && dest[0] !== "c"))
			return undefined;
		if (dest[1] !== rank) return undefined;
		const from = `${dest[0] === "g" ? "h" : "a"}${rank}`;
		const to = `${dest[0] === "g" ? "f" : "d"}${rank}`;
		const rook = pieces[from];
		if (rook === undefined) return undefined;
		if (rook.role !== "rook" || rook.color !== piece.color) return undefined;
		return { from, to };
	};

	/** Ghosts a locally captured piece beneath the capturer (chessground parity). */
	const fadeOutView = (view: PieceView): void => {
		const duration = effectiveAnimDuration(config.animation);
		if (duration <= 0) return; // ghost already removed; plain instant capture
		setFading((list) => [
			...list,
			{ id: view.id, square: view.square, piece: { ...view.piece } },
		]);
		fadeTimers.set(
			view.id,
			setTimeout(() => removeFading(view.id), duration + 20),
		);
	};

	const applyUserMove = (
		orig: Square,
		dest: Square,
		autoCastle: boolean,
		ghostCapture: boolean,
	): AppliedMove => {
		if (orig === dest) return {};
		const piece = pieces[orig];
		if (!piece) return {};
		const captured = pieces[dest];
		const movedId = views.find((v) => v.square === orig)?.id;
		const rook = autoCastle ? castleRookSquares(piece, orig, dest) : undefined;
		setPieces(
			produce((p) => {
				p[dest] = piece;
				delete p[orig];
				if (rook) {
					const rookPiece = p[rook.from];
					if (rookPiece) {
						p[rook.to] = rookPiece;
						delete p[rook.from];
					}
				}
			}),
		);
		let capturedView: PieceView | undefined;
		setViews(
			produce((v) => {
				// Remove the captured piece's view first, then move the mover
				// onto dest — otherwise both stack on the same square.
				const capturedIndex = v.findIndex(
					(view) => view.square === dest && view.id !== movedId,
				);
				if (capturedIndex >= 0) {
					[capturedView] = v.splice(capturedIndex, 1);
				}
				for (const view of v) {
					if (view.square === orig) view.square = dest;
					else if (rook && view.square === rook.from) view.square = rook.to;
				}
			}),
		);
		if (capturedView && ghostCapture) fadeOutView(capturedView);
		return { captured, movedId };
	};

	const applyDropOff = (sq: Square): void => {
		setPieces(
			produce((p) => {
				delete p[sq];
			}),
		);
		setViews(
			produce((v) => {
				const index = v.findIndex((view) => view.square === sq);
				if (index >= 0) v.splice(index, 1);
			}),
		);
	};

	const PROMO_LETTERS: Record<string, Role> = {
		q: "queen",
		r: "rook",
		b: "bishop",
		n: "knight",
	};

	/** Applies and animates a programmatic move; `promo` swaps the piece role. */
	const applyProgrammaticMove = (
		from: Square,
		to: Square,
		promo?: Role,
	): void => {
		if (from === to) return;
		const piece = pieces[from];
		if (!piece) return;
		const { movedId } = applyUserMove(from, to, config.autoCastle, true);
		if (promo) {
			setPieces(
				produce((p) => {
					const dest = p[to];
					if (dest) dest.role = promo;
				}),
			);
			setViews(
				produce((v) => {
					const view = v.find((x) => x.square === to);
					if (view) view.piece = { ...view.piece, role: promo };
				}),
			);
		}
		const duration = effectiveAnimDuration(config.animation);
		if (duration > 0 && movedId !== undefined) {
			const orientation = config.orientation;
			queueMicrotask(() => {
				const el = pieceEls.get(movedId);
				if (el) animateMove(el, from, to, orientation, duration);
			});
		}
		config.events?.change?.();
	};

	/** Programmatic move from UCI notation (e.g. "e2e4", "e7e8q"). */
	const applyMoveUci = (uci: string): void => {
		const match = /^([a-h][1-8])([a-h][1-8])([qrbn])?$/.exec(
			uci.trim().toLowerCase(),
		);
		if (!match) return;
		const from = match[1];
		const to = match[2];
		if (from === to) return;
		const promo = match[3] ? PROMO_LETTERS[match[3]] : undefined;
		applyProgrammaticMove(from, to, promo);
	};

	createEffect(() => {
		const fen = config.fen;
		const duration = untrack(() => effectiveAnimDuration(config.animation));
		const orientation = untrack(() => config.orientation);
		const intents = setFromFen(fen, {
			fadeCaptures: duration > 0,
			duration,
		});
		if (intents.moved.length === 0) return;
		// Refs register during the flush triggered above; run after it.
		queueMicrotask(() => {
			if (duration <= 0) return;
			for (const m of intents.moved) {
				const el = pieceEls.get(m.id);
				if (el) animateMove(el, m.from, m.to, orientation, duration);
			}
		});
	});

	// Flipping the board recomputes all transforms; cancel in-flight animations.
	createEffect(() => {
		config.orientation;
		untrack(() => {
			cancelAnimations(pieceEls.values());
		});
	});

	createEffect(() => {
		const uci = config.moveUci;
		if (!uci) return;
		// Only `moveUci` is tracked; otherwise piece reads would re-run the
		// effect on every position change and replay the move.
		untrack(() => applyMoveUci(uci));
	});

	onCleanup(() => {
		for (const timer of fadeTimers.values()) clearTimeout(timer);
	});

	return {
		pieces,
		views,
		fading,
		pieceEls,
		checkSquare,
		selected,
		setSelected,
		setFromFen,
		applyUserMove,
		applyDropOff,
		applyProgrammaticMove,
	};
}
