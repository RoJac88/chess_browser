import {
	Board,
	type BoardApi,
	type Color,
	type Piece,
	type Role,
	readFen,
	type Square,
	writeFen,
} from "solid-chessboard";
import {
	batch,
	createEffect,
	createMemo,
	createSignal,
	For,
	onCleanup,
	onMount,
} from "solid-js";
import {
	emptyFenState,
	type FullFen,
	formatFen,
	INITIAL_FEN,
	parseFen,
} from "../../lib/chess/fen";
import { DeleteIcon, HandIcon } from "../icons";
import { Button } from "../ui/Button";
import { CheckboxRow } from "../ui/CheckboxRow";
import "./BoardEditor.css";

/** Unified board editing tool: move, place a piece, or delete. */
export type EditorTool =
	| { kind: "hand" }
	| { kind: "trash" }
	| { kind: "piece"; color: Color; role: Role };

export interface BoardEditorChange {
	/** `"load"` replaces the whole position (FEN input, Initial Position);
	 * `"edit"` mutates it (tools, drags, rights). */
	kind: "load" | "edit";
	/** Full canonical FEN after the change. */
	fen: string;
	pieces: Record<Square, Piece>;
}

export interface BoardEditorApi {
	/** Parses and loads a full FEN; returns false when it is invalid. */
	loadFen(fen: string): boolean;
	/** Replaces the piece placement, keeping turn/rights/counters. */
	setPieces(pieces: Record<Square, Piece>): void;
	getFen(): string;
	clearToolSelection(): void;
}

interface BoardEditorProps {
	initialFen?: string;
	orientation?: Color;
	onChange?: (change: BoardEditorChange) => void;
	ref?: (api: BoardEditorApi) => void;
}

const TOOL_ROLES: Role[] = [
	"king",
	"queen",
	"rook",
	"bishop",
	"knight",
	"pawn",
];
const COLORS: Color[] = ["white", "black"];

function sameTool(a: EditorTool | null, b: EditorTool): boolean {
	if (!a || a.kind !== b.kind) return false;
	if (a.kind !== "piece" || b.kind !== "piece") return true;
	return a.color === b.color && a.role === b.role;
}

/** Square under the pointer: pieces are pointer-transparent, so the event
 * target is (or is inside) the square element. */
function squareFromEvent(e: Event): Square | undefined {
	return (
		(e.target as Element | null)
			?.closest?.("[data-square]")
			?.getAttribute("data-square") ?? undefined
	);
}

export function BoardEditor(props: BoardEditorProps) {
	let boardEl: HTMLDivElement | undefined;
	let api: BoardApi | null = null;
	let fenInput: HTMLInputElement | undefined;

	const initial =
		parseFen(props.initialFen?.trim() ?? INITIAL_FEN) ?? emptyFenState();

	const [boardPieces, setBoardPieces] = createSignal<Record<Square, Piece>>(
		initial.pieces,
	);
	const [tool, setTool] = createSignal<EditorTool | null>({ kind: "hand" });
	const [turn, setTurn] = createSignal<Color>(initial.turn);
	const [whiteOO, setWhiteOO] = createSignal(initial.castling.whiteOO);
	const [whiteOOO, setWhiteOOO] = createSignal(initial.castling.whiteOOO);
	const [blackOO, setBlackOO] = createSignal(initial.castling.blackOO);
	const [blackOOO, setBlackOOO] = createSignal(initial.castling.blackOOO);
	const [ep, setEp] = createSignal<Square | null>(initial.ep);
	const [halfmove, setHalfmove] = createSignal(initial.halfmove);
	const [fullmove, setFullmove] = createSignal(initial.fullmove);
	const [fenText, setFenText] = createSignal(formatFen(initial));
	const [fenInvalid, setFenInvalid] = createSignal(false);

	const fullFen = createMemo(() =>
		formatFen({
			pieces: boardPieces(),
			turn: turn(),
			castling: {
				whiteOO: whiteOO(),
				whiteOOO: whiteOOO(),
				blackOO: blackOO(),
				blackOOO: blackOOO(),
			},
			ep: ep(),
			halfmove: halfmove(),
			fullmove: fullmove(),
		}),
	);

	const placement = createMemo(() => writeFen(boardPieces()));

	// The FEN box mirrors the computed board FEN; the direct DOM write covers
	// the controlled-input case where the new value equals the stored signal.
	createEffect(() => {
		const fen = fullFen();
		setFenText(fen);
		if (fenInput && fenInput.value !== fen) fenInput.value = fen;
	});

	function writeFenInput(value: string) {
		setFenText(value);
		if (fenInput && fenInput.value !== value) fenInput.value = value;
	}

	function emit(kind: BoardEditorChange["kind"]) {
		props.onChange?.({ kind, fen: fullFen(), pieces: boardPieces() });
	}

	function applyFenState(state: FullFen, kind: BoardEditorChange["kind"]) {
		batch(() => {
			setBoardPieces(state.pieces);
			setTurn(state.turn);
			setWhiteOO(state.castling.whiteOO);
			setWhiteOOO(state.castling.whiteOOO);
			setBlackOO(state.castling.blackOO);
			setBlackOOO(state.castling.blackOOO);
			setEp(state.ep);
			setHalfmove(state.halfmove);
			setFullmove(state.fullmove);
		});
		emit(kind);
	}

	function loadFenInternal(fen: string): boolean {
		const parsed = parseFen(fen);
		if (!parsed) return false;
		applyFenState(parsed, "load");
		setFenInvalid(false);
		writeFenInput(formatFen(parsed));
		return true;
	}

	function handleFenChange(value: string) {
		setFenText(value);
		const parsed = parseFen(value);
		if (!parsed) {
			setFenInvalid(true);
			return;
		}
		setFenInvalid(false);
		applyFenState(parsed, "load");
		writeFenInput(formatFen(parsed));
	}

	function handleFenBlur() {
		const parsed = parseFen(fenInput?.value ?? fenText());
		setFenInvalid(false);
		// Valid text was already applied on input; only normalize formatting.
		// Invalid (or partial) text restores the current board FEN.
		writeFenInput(parsed ? formatFen(parsed) : fullFen());
	}

	function selectTool(next: EditorTool) {
		setTool((prev) => (sameTool(prev, next) ? null : next));
	}

	function isPieceToolSelected(color: Color, role: Role): boolean {
		const current = tool();
		return (
			current?.kind === "piece" &&
			current.color === color &&
			current.role === role
		);
	}

	function placePiece(key: Square, color: Color, role: Role) {
		const existing = boardPieces()[key];
		if (existing && existing.color === color && existing.role === role) return;
		setBoardPieces((prev) => ({ ...prev, [key]: { color, role } }));
		emit("edit");
	}

	function removePiece(key: Square) {
		if (!boardPieces()[key]) return;
		setBoardPieces((prev) => {
			const next = { ...prev };
			delete next[key];
			return next;
		});
		emit("edit");
	}

	function handleSquareClick(key: Square) {
		const current = tool();
		if (!current || current.kind === "hand") return;
		if (current.kind === "trash") {
			removePiece(key);
			return;
		}
		placePiece(key, current.color, current.role);
	}

	function handleSquareRightClick(key: Square) {
		const current = tool();
		if (!current) return;
		if (current.kind === "hand") {
			// Same effect as a left click with the trash tool.
			removePiece(key);
			return;
		}
		if (current.kind !== "piece") return;
		// Cycle the tool's own piece: empty → nothing, own color → flip,
		// opposite color → remove. Other pieces are left untouched.
		const piece = boardPieces()[key];
		if (!piece || piece.role !== current.role) return;
		if (piece.color === current.color) {
			placePiece(
				key,
				current.color === "white" ? "black" : "white",
				current.role,
			);
		} else {
			removePiece(key);
		}
	}

	// Free-mode drags and drop-off deletes are applied optimistically by the
	// board; the change event syncs the new placement back into our map.
	function handleBoardChange() {
		if (!api) return;
		const next = readFen(api.getFen());
		if (writeFen(next) === placement()) return;
		setBoardPieces(next);
		emit("edit");
	}

	function handleClick(e: MouseEvent) {
		const key = squareFromEvent(e);
		if (key) handleSquareClick(key);
	}

	function handleRightClick(e: MouseEvent) {
		e.preventDefault();
		const key = squareFromEvent(e);
		if (key) handleSquareRightClick(key);
	}

	function handleTurn(color: Color) {
		if (turn() === color) return;
		setTurn(color);
		emit("edit");
	}

	function clearBoard() {
		batch(() => {
			setBoardPieces({});
			setWhiteOO(false);
			setWhiteOOO(false);
			setBlackOO(false);
			setBlackOOO(false);
			setEp(null);
			setHalfmove(0);
			setFullmove(1);
		});
		emit("edit");
	}

	function initialPosition() {
		loadFenInternal(INITIAL_FEN);
	}

	const editorApi: BoardEditorApi = {
		loadFen: (fen) => loadFenInternal(fen),
		setPieces: (pieces) => {
			setBoardPieces(pieces);
			emit("edit");
		},
		getFen: () => fullFen(),
		clearToolSelection: () => setTool(null),
	};
	props.ref?.(editorApi);

	onMount(() => {
		const el = boardEl;
		if (!el) return;
		el.addEventListener("contextmenu", handleRightClick);
		el.addEventListener("click", handleClick);
		const preventWheel = (e: WheelEvent) => e.preventDefault();
		el.addEventListener("wheel", preventWheel, { passive: false });
		onCleanup(() => {
			el.removeEventListener("contextmenu", handleRightClick);
			el.removeEventListener("click", handleClick);
			el.removeEventListener("wheel", preventWheel);
		});
	});

	const toolRow = (color: Color) => (
		<div class="board-editor__tool-row">
			<span class="board-editor__tool-label">
				{color === "white" ? "White" : "Black"}
			</span>
			<button
				type="button"
				class="board-editor__tool"
				classList={{
					"board-editor__tool--selected": tool()?.kind === "hand",
				}}
				onClick={() => selectTool({ kind: "hand" })}
				title="Move pieces"
				aria-label="Move pieces (hand)"
			>
				<HandIcon size={20} />
			</button>
			<For each={TOOL_ROLES}>
				{(role) => (
					<button
						type="button"
						class="board-editor__tool"
						classList={{
							"board-editor__tool--selected": isPieceToolSelected(color, role),
						}}
						onClick={() => selectTool({ kind: "piece", color, role })}
						title={`${color === "white" ? "White" : "Black"} ${role}`}
						aria-label={`Place ${color} ${role}`}
					>
						{/* Same piece assets as the board (--scg-piece-* vars). */}
						<div class={`scg-piece ${role} ${color}`} aria-hidden="true" />
					</button>
				)}
			</For>
			<button
				type="button"
				class="board-editor__tool"
				classList={{
					"board-editor__tool--selected": tool()?.kind === "trash",
				}}
				onClick={() => selectTool({ kind: "trash" })}
				title="Delete pieces"
				aria-label="Delete pieces (trash)"
			>
				<DeleteIcon size={20} />
			</button>
		</div>
	);

	return (
		<div
			class="board-editor"
			classList={{
				"board-editor--tool-hand": tool()?.kind === "hand",
				"board-editor--tool-piece": tool()?.kind === "piece",
				"board-editor--tool-trash": tool()?.kind === "trash",
			}}
		>
			<div class="board-editor__main">
				<div class="board-editor__board" ref={boardEl}>
					<Board
						config={{
							fen: placement(),
							orientation: props.orientation ?? "white",
							movable: { free: true, color: "both" },
							draggable: { enabled: true, deleteOnDropOff: true },
							selectable: { enabled: false },
							highlight: { lastMove: false, check: false },
							coordinates: true,
							events: { change: handleBoardChange },
						}}
						ref={(a) => (api = a)}
					/>
				</div>

				<div class="board-editor__side">
					<div class="board-editor__side-section">
						<span class="board-editor__side-title">Side to move</span>
						<div class="board-editor__turn">
							<button
								type="button"
								class="board-editor__turn-btn"
								classList={{
									"board-editor__turn-btn--selected": turn() === "white",
								}}
								onClick={() => handleTurn("white")}
							>
								White
							</button>
							<button
								type="button"
								class="board-editor__turn-btn"
								classList={{
									"board-editor__turn-btn--selected": turn() === "black",
								}}
								onClick={() => handleTurn("black")}
							>
								Black
							</button>
						</div>
					</div>

					<div class="board-editor__side-section">
						<span class="board-editor__side-title">Castling rights</span>
						<div class="board-editor__castling">
							<CheckboxRow
								checked={whiteOO()}
								onChange={(checked) => {
									setWhiteOO(checked);
									emit("edit");
								}}
								label="White O-O"
							/>
							<CheckboxRow
								checked={whiteOOO()}
								onChange={(checked) => {
									setWhiteOOO(checked);
									emit("edit");
								}}
								label="White O-O-O"
							/>
							<CheckboxRow
								checked={blackOO()}
								onChange={(checked) => {
									setBlackOO(checked);
									emit("edit");
								}}
								label="Black O-O"
							/>
							<CheckboxRow
								checked={blackOOO()}
								onChange={(checked) => {
									setBlackOOO(checked);
									emit("edit");
								}}
								label="Black O-O-O"
							/>
						</div>
					</div>
				</div>
			</div>

			<div class="board-editor__tools">
				<For each={COLORS}>{(color) => toolRow(color)}</For>
			</div>

			<div class="board-editor__fen">
				<label class="board-editor__fen-label" for="board-editor-fen-input">
					FEN
				</label>
				<input
					id="board-editor-fen-input"
					ref={(el) => (fenInput = el)}
					class="text-input board-editor__fen-input"
					classList={{
						"board-editor__fen-input--invalid": fenInvalid(),
					}}
					type="text"
					spellcheck={false}
					autocomplete="off"
					value={fenText()}
					onInput={(e) => handleFenChange(e.currentTarget.value)}
					onBlur={handleFenBlur}
				/>
			</div>

			<div class="board-editor__actions">
				<Button variant="default" onClick={clearBoard}>
					Clear Board
				</Button>
				<Button variant="default" onClick={initialPosition}>
					Initial Position
				</Button>
			</div>
		</div>
	);
}
