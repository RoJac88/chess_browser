/** Side to move / piece color. */
export type Color = "white" | "black";

/** Board square in algebraic notation, e.g. "e4". */
export type Square = string;

/** Chess piece role. */
export type Role = "pawn" | "knight" | "bishop" | "rook" | "queen" | "king";

/** A piece on the board. */
export interface Piece {
	role: Role;
	color: Color;
}

/** Chess position in Forsyth-Edwards notation. */
export type FEN = string;

/** Legal destinations per origin square, e.g. `Map{"e2" => ["e3", "e4"]}`. */
export type Dests = Map<Square, Square[]>;

/** Input handling mode. `"cg"` is chessground-style input. */
export type InputMode = "cg" | "heumas";

/** Asset lookup key for a piece image, e.g. `"wK"`. */
export type PieceKey =
	| "wp"
	| "wn"
	| "wb"
	| "wr"
	| "wq"
	| "wk"
	| "bp"
	| "bn"
	| "bb"
	| "br"
	| "bq"
	| "bk";

/**
 * Board and piece image sources. The component applies these as CSS custom
 * properties (`--scg-piece-wK`, `--scg-board-bg`, ...) and the defaults follow
 * the host's public asset conventions: `/piece/<set>/<c><L>.<ext>` for pieces
 * and `/boards/<name>.<ext>` for the board background.
 */
export interface AssetsConfig {
	/** Piece set name following the `/piece/<set>/` path convention, e.g. `"merida"`. */
	pieceSet?: string;
	/** File extension used with `pieceSet`. Defaults to `"svg"`. */
	pieceSetExtension?: string;
	/** Explicit per-piece URLs, keyed by `PieceKey`. Overrides `pieceSet`. */
	pieceUrls?: Partial<Record<PieceKey, string>>;
	/** Board background image URL, e.g. `/boards/wood.jpg`. */
	boardBackground?: string;
	/** CSS `background-size` for the board image. Defaults to `"cover"`. */
	boardBackgroundSize?: string;
	/** Light square color for the checkerboard fallback (when `boardBackground` is unset). */
	lightSquareColor?: string;
	/** Dark square color for the checkerboard fallback (when `boardBackground` is unset). */
	darkSquareColor?: string;
}

/** Metadata passed to move event handlers. */
export interface MoveMetadata {
	/** The move was played as a premove. */
	premove: boolean;
	/** The move was played as a predrop. */
	predrop: boolean;
	/** The piece captured by this move, if any. */
	captured?: Piece;
}

/** Stroke style for one drawable brush (see `DRAW_BRUSHES`). */
export interface DrawBrush {
	/**
	 * Stroke/fill color. Brush defaults are `var(--scg-brush-<name>, <hex>)`
	 * references so hosts can retheme every arrow/circle from CSS; the built-in
	 * hex is the fallback. Concrete colors (shape.color, host brush overrides)
	 * replace the reference entirely.
	 */
	color: string;
	opacity: number;
	lineWidth: number;
	/** SVG `stroke-dasharray` applied to arrows (circles are never dashed). */
	dashArray?: string;
}

/** Host brush overrides: per-name partial patches over the built-in table. */
export type BrushOverrides = Partial<Record<string, Partial<DrawBrush>>>;

/** Vector drawing overlay shape (minimal port of chessground's `DrawShape`; finalized in the drawing phase). */
export interface DrawShape {
	orig: Square;
	dest?: Square;
	/** Brush name, e.g. `"green" | "red" | "blue" | "yellow"`. */
	brush?: string;
	/** Free-form CSS color overriding `brush`. */
	color?: string;
	opacity?: number;
	/** Stroke width modifier in px. */
	lineWidth?: number;
	/** Piece annotation rendered on the shape's origin square. */
	piece?: Piece;
	/**
	 * Inline SVG fragment drawn over the shape's origin square. Authored in a
	 * 0–100 local box (chessground's custom-svg convention: the box maps onto
	 * one square anchored at its top-left corner, y down) and rendered in the
	 * custom-shapes layer above arrows/circles. Requires no `brush`: a shape
	 * with `customSvg` and no brush renders the fragment instead of an
	 * arrow/circle, and the fragment may poke outside the square.
	 */
	customSvg?: string;
}

export interface MovableConfig {
	/** All moves are valid (board editor mode). */
	free?: boolean;
	/** Color(s) allowed to move; `undefined` means no scripted movement. */
	color?: Color | "both";
	/** Legal destinations provided by the host app. */
	dests?: Dests;
	/** Render destination markers. */
	showDests?: boolean;
	events?: {
		/** Called after the move has been played on the board. */
		after?: (orig: Square, dest: Square, metadata: MoveMetadata) => void;
	};
}

export interface DraggableConfig {
	enabled?: boolean;
	/** Minimum drag distance in px before a press becomes a drag. */
	distance?: number;
	showGhost?: boolean;
	/** Remove the piece when it is dropped off the board. */
	deleteOnDropOff?: boolean;
}

export interface SelectableConfig {
	enabled?: boolean;
}

export interface DrawableConfig {
	/** Drawing input is enabled. */
	enabled?: boolean;
	/** Shapes are visible (even when input is disabled). */
	visible?: boolean;
	shapes?: DrawShape[];
	/**
	 * Host-owned shapes (previous-move and engine suggestion arrows) rendered
	 * beneath user shapes at full layer opacity. They are not editable by
	 * drawing gestures and never emitted through `onChange`.
	 */
	autoShapes?: DrawShape[];
	/** Per-brush color/width/dash overrides merged over the built-in table. */
	brushes?: BrushOverrides;
	onChange?: (shapes: DrawShape[]) => void;
}

/** A Heumas press query: on a controllable piece, or on a target square. */
export type HeumasQuery =
	| { kind: "piece"; square: Square } // pressed on a piece: rank destinations
	| { kind: "square"; square: Square }; // pressed on a target square: rank source pieces

/** One ranked Heumas suggestion: play `orig` → `dest`. */
export interface HeumasSuggestion {
	orig: Square;
	dest: Square;
}

/**
 * Ranked best-first suggester. An empty array means no suggestion is
 * available (the gesture falls back to a no-op). The real implementation
 * calls into the chess engine; the component only consumes the results.
 */
export type HeumasSuggester = (
	query: HeumasQuery,
	context: { fen: string; turnColor: Color },
) => HeumasSuggestion[];

/** Heumas mode configuration. */
export interface HeumasConfig {
	/** Ranked suggestion source (see `HeumasSuggester`). */
	suggest: HeumasSuggester;
	/** Cap cycling depth. Defaults to 5. */
	maxSuggestions?: number;
	/** How long a press must last before it becomes a hold/preview, in ms. Defaults to 150. */
	holdThresholdMs?: number;
}

export interface BoardEvents {
	/** Called after a move has been played on the board. */
	move?: (orig: Square, dest: Square, meta: MoveMetadata) => void;
	/**
	 * Called on every selection change: with the square when a piece is
	 * selected, and with `undefined` on deselection (including when a move
	 * clears the selection).
	 */
	select?: (square: Square | undefined) => void;
	/** Called after the board situation changes. */
	change?: () => void;
	/**
	 * Called instead of `move` when a pawn move reaches the last rank and the
	 * host needs to ask for a promotion piece (mirrors the host's current flow).
	 */
	promotion?: (orig: Square, dest: Square) => void;
}

/**
 * Public configuration contract for `<Board>` — modeled on chessground's
 * `Config`. Every field except `fen` is optional with a chessground-compatible
 * default (see `src/defaults.ts`).
 */
export interface BoardConfig {
	/** Chess position in FEN. */
	fen: string;
	orientation?: Color;
	turnColor?: Color;
	/** Disable all input bindings. */
	viewOnly?: boolean;
	/** Render file/rank coordinates. */
	coordinates?: boolean;
	/**
	 * Prevent the browser context menu on the board. Must be `false` in heumas
	 * mode — right-click is part of that input mode.
	 */
	disableContextMenu?: boolean;

	highlight?: {
		/** Highlight the squares of `lastMove`. */
		lastMove?: boolean;
		/** Highlight the king square of `check`. */
		check?: boolean;
	};
	animation?: {
		enabled?: boolean;
		/** Duration in ms. Values below 70 disable animation (chessground parity). */
		duration?: number;
	};

	movable?: MovableConfig;
	draggable?: DraggableConfig;
	selectable?: SelectableConfig;

	/** Squares of the last move, e.g. `["e2", "e4"]`. */
	lastMove?: [Square, Square];
	/** King color in check; `true` resolves to `turnColor`. */
	check?: Color | boolean;

	/** Selects the input handling mode. */
	inputMode?: InputMode;
	/** Heumas mode configuration (suggester + tuning); used when `inputMode` is `"heumas"`. */
	heumas?: HeumasConfig;

	/** Immediately complete castling by moving the rook after the king move. */
	autoCastle?: boolean;
	/** Programmatic move in UCI notation, e.g. `"e2e4"` or `"e7e8q"`. */
	moveUci?: string;

	drawable?: DrawableConfig;

	/** Board and piece image sources. */
	assets?: AssetsConfig;

	events?: BoardEvents;
}

/** Nested config groups with defaults resolved — the internal store's shape. */
export interface ResolvedBoardConfig extends BoardConfig {
	orientation: Color;
	turnColor: Color;
	viewOnly: boolean;
	coordinates: boolean;
	disableContextMenu: boolean;
	highlight: { lastMove: boolean; check: boolean };
	animation: { enabled: boolean; duration: number };
	movable: {
		free: boolean;
		color?: Color | "both";
		dests?: Dests;
		showDests: boolean;
		events?: MovableConfig["events"];
	};
	draggable: {
		enabled: boolean;
		distance: number;
		showGhost: boolean;
		deleteOnDropOff: boolean;
	};
	selectable: { enabled: boolean };
	inputMode: InputMode;
	autoCastle: boolean;
	assets: AssetsConfig;
}
