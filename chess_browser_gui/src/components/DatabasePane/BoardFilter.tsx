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
	createEffect,
	createMemo,
	createSignal,
	onCleanup,
	onMount,
} from "solid-js";
import { useAction } from "../../actions";
import { listBoardStates } from "../../commands";
import { useTauriEvent } from "../../lib/composables";
import { CloseIcon } from "../icons";
import { Button } from "../ui/Button";
import { CheckboxRow } from "../ui/CheckboxRow";
import { SelectField } from "../ui/SelectField";

const INITIAL_FEN = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

type PalettePiece = { color: Color; role: Role } | "delete" | null;

export interface BoardFilterOutput {
	mode: "exact" | "mask";
	fen?: string;
	pieces?: { piece: string; color: string; square: string }[];
}

interface BoardWindow {
	label: string;
	title: string;
	fen: string;
}

interface BoardFilterProps {
	activeTab: string;
	onChange: (output: BoardFilterOutput | null) => void;
	initialBoard?: BoardFilterOutput | null;
}

function fenCastling(fen: string): { oo: boolean; ooo: boolean; ep: boolean } {
	const parts = fen.split(" ");
	const castling = parts[2] || "-";
	const ep = parts[3] || "-";
	return {
		oo: castling.includes("K") || castling.includes("k"),
		ooo: castling.includes("Q") || castling.includes("q"),
		ep: ep !== "-",
	};
}

function fenToPieceInfo(
	placement: string,
): { piece: Role; color: Color; square: Square }[] {
	const ranks = placement.split("/");
	const roleMap: Record<string, Role> = {
		p: "pawn",
		n: "knight",
		b: "bishop",
		r: "rook",
		q: "queen",
		k: "king",
	};
	const pieces: { piece: Role; color: Color; square: Square }[] = [];
	for (let r = 0; r < 8; r++) {
		const rank = ranks[r];
		if (!rank) continue;
		let file = 0;
		for (const ch of rank) {
			if (ch >= "1" && ch <= "8") {
				file += Number.parseInt(ch, 10);
			} else {
				const square = `${"abcdefgh"[file]}${8 - r}`;
				const color: Color = ch === ch.toUpperCase() ? "white" : "black";
				const piece = roleMap[ch.toLowerCase()];
				if (piece) pieces.push({ piece, color, square });
				file++;
			}
		}
	}
	return pieces;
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

export function BoardFilter(props: BoardFilterProps) {
	let boardEl!: HTMLDivElement;
	let api: BoardApi | null = null;

	const [boardPieces, setBoardPieces] = createSignal<Record<Square, Piece>>({});
	const [selectedPalette, setSelectedPalette] =
		createSignal<PalettePiece>(null);
	const [mode, setMode] = createSignal<"exact" | "mask">("mask");
	const [oo, setOo] = createSignal(false);
	const [ooo, setOoo] = createSignal(false);
	const [ep, setEp] = createSignal(false);
	const [boardWindows, setBoardWindows] = createSignal<BoardWindow[]>([]);
	const [selectedWindow, setSelectedWindow] = createSignal("");
	const [sourceFen, setSourceFen] = createSignal<string | null>(null);

	const placement = createMemo(() => writeFen(boardPieces()));

	const selectedBoard = createMemo(
		() => boardWindows().find((w) => w.label === selectedWindow()) ?? null,
	);

	createEffect(() => {
		const sw = selectedWindow();
		if (sw && !boardWindows().some((w) => w.label === sw))
			setSelectedWindow("");
	});

	function emitChange() {
		const info = fenToPieceInfo(placement());
		const hasPieces = info.length > 0;

		if (mode() === "exact" && hasPieces) {
			const src = sourceFen();
			const fen = src ?? placement();
			props.onChange({ mode: "exact", fen, pieces: info });
		} else if (hasPieces) {
			props.onChange({ mode: "mask", pieces: info });
		} else {
			props.onChange(null);
		}
	}

	// Free-mode drags and drop-off deletes are applied optimistically by the
	// board; the change event syncs the new placement back into our map.
	function handleBoardChange() {
		if (!api) return;
		setBoardPieces(readFen(api.getFen()));
		emitChange();
	}

	function placePiece(key: Square, color: Color, role: Role) {
		setBoardPieces((prev) => ({ ...prev, [key]: { color, role } }));
		if (mode() === "exact") setMode("mask");
		setSourceFen(null);
		emitChange();
	}

	function removePiece(key: Square) {
		setBoardPieces((prev) => {
			const next = { ...prev };
			delete next[key];
			return next;
		});
		if (mode() === "exact") setMode("mask");
		setSourceFen(null);
		emitChange();
	}

	function handleSquareClick(key: Square) {
		const sel = selectedPalette();
		if (!sel) return;

		if (sel === "delete") {
			if (boardPieces()[key]) removePiece(key);
		} else {
			placePiece(key, sel.color, sel.role);
		}
	}

	function handleBoardClick(e: MouseEvent) {
		const key = squareFromEvent(e);
		if (key) handleSquareClick(key);
	}

	function handleRightClick(e: MouseEvent) {
		e.preventDefault();
		const sel = selectedPalette();
		if (!sel || sel === "delete") return;
		const key = squareFromEvent(e);
		if (!key) return;
		const oppColor = sel.color === "white" ? "black" : "white";
		placePiece(key, oppColor, sel.role);
	}

	function setBoardFromFen(fen: string) {
		setBoardPieces(readFen(fen));
		const c = fenCastling(fen);
		setOo(c.oo);
		setOoo(c.ooo);
		setEp(c.ep);
		setMode("exact");
		setSourceFen(fen);
		emitChange();
	}

	function clearBoard() {
		setBoardPieces({});
		setOo(false);
		setOoo(false);
		setEp(false);
		setMode("mask");
		setSelectedPalette(null);
		setSourceFen(null);
		emitChange();
	}

	function initialPosition() {
		setBoardPieces(readFen(INITIAL_FEN));
		setOo(true);
		setOoo(true);
		setEp(false);
		setMode("exact");
		setSelectedPalette(null);
		setSourceFen(INITIAL_FEN);
		emitChange();
	}

	async function refreshBoardWindows() {
		let states: BoardWindow[] = [];
		try {
			states = await listBoardStates();
		} catch {
			states = [];
		}
		const prev = boardWindows();
		const same =
			states.length === prev.length &&
			states.every((s) =>
				prev.some(
					(p) => p.label === s.label && p.title === s.title && p.fen === s.fen,
				),
			);
		if (!same) setBoardWindows(states);
	}

	useTauriEvent("board-states-changed", () => void refreshBoardWindows());

	async function handleCopyBoard() {
		const sw = selectedWindow();
		if (!sw) return;
		const win = boardWindows().find((w) => w.label === sw);
		if (!win) return;
		setBoardFromFen(win.fen);
	}

	function handlePaletteClick(piece: PalettePiece) {
		setSelectedPalette((prev) => (prev === piece ? null : piece));
	}

	function restoreFromOutput(output: BoardFilterOutput) {
		if (output.mode === "exact" && output.fen) {
			setBoardPieces(readFen(output.fen));
			const c = fenCastling(output.fen);
			setOo(c.oo);
			setOoo(c.ooo);
			setEp(c.ep);
			setMode("exact");
			setSourceFen(output.fen);
		} else if (
			output.mode === "mask" &&
			output.pieces &&
			output.pieces.length > 0
		) {
			// pieces arrive as plain strings from the persisted filter payload; values are produced by this component
			const map: Record<Square, Piece> = {};
			for (const p of output.pieces) {
				map[p.square] = {
					color: p.color as Color,
					role: p.piece as Role,
				};
			}
			setBoardPieces(map);
			setMode("mask");
			setSourceFen(null);
		}
	}

	onMount(() => {
		boardEl.addEventListener("contextmenu", handleRightClick);
		boardEl.addEventListener("click", handleBoardClick);
		boardEl.addEventListener("wheel", (e) => e.preventDefault(), {
			passive: false,
		});
		onCleanup(() => {
			boardEl.removeEventListener("contextmenu", handleRightClick);
			boardEl.removeEventListener("click", handleBoardClick);
		});

		refreshBoardWindows();

		if (props.initialBoard) {
			restoreFromOutput(props.initialBoard);
		}

		emitChange();
	});

	useAction({
		id: "board-filter.clear-palette",
		run: () => setSelectedPalette(null),
		preventDefault: false,
	});

	createEffect(() => {
		if (props.activeTab !== "board") setSelectedPalette(null);
	});

	const palette: { color: Color; role: Role; label: string }[] = [
		{ color: "white", role: "king", label: "♔" },
		{ color: "white", role: "queen", label: "♕" },
		{ color: "white", role: "rook", label: "♖" },
		{ color: "white", role: "bishop", label: "♗" },
		{ color: "white", role: "knight", label: "♘" },
		{ color: "white", role: "pawn", label: "♙" },
		{ color: "black", role: "king", label: "♚" },
		{ color: "black", role: "queen", label: "♛" },
		{ color: "black", role: "rook", label: "♜" },
		{ color: "black", role: "bishop", label: "♝" },
		{ color: "black", role: "knight", label: "♞" },
		{ color: "black", role: "pawn", label: "♟" },
	];

	return (
		<div
			class="board-filter"
			classList={{ "board-filter--palette-active": selectedPalette() !== null }}
		>
			<div
				class="board-filter__mode-indicator"
				classList={{
					"board-filter__mode-indicator--exact": mode() === "exact",
					"board-filter__mode-indicator--mask": mode() !== "exact",
				}}
			>
				{mode() === "exact" ? "Exact Position Search" : "Mask Search"}
			</div>

			<div class="board-filter__board" ref={boardEl}>
				<Board
					config={{
						fen: placement(),
						orientation: "white",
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

			<div class="board-filter__palette">
				<div class="board-filter__palette-row">
					<span class="board-filter__palette-label">White</span>
					{palette.slice(0, 6).map((p) => {
						const sel = selectedPalette();
						const isSel =
							sel !== null &&
							sel !== "delete" &&
							sel.color === p.color &&
							sel.role === p.role;
						return (
							<button
								type="button"
								class="board-filter__palette-piece"
								classList={{ "board-filter__palette-piece--selected": isSel }}
								onClick={() =>
									handlePaletteClick({ color: p.color, role: p.role })
								}
							>
								{p.label}
							</button>
						);
					})}
				</div>
				<div class="board-filter__palette-row">
					<span class="board-filter__palette-label">Black</span>
					{palette.slice(6).map((p) => {
						const sel = selectedPalette();
						const isSel =
							sel !== null &&
							sel !== "delete" &&
							sel.color === p.color &&
							sel.role === p.role;
						return (
							<button
								type="button"
								class="board-filter__palette-piece board-filter__palette-piece--black"
								classList={{ "board-filter__palette-piece--selected": isSel }}
								onClick={() =>
									handlePaletteClick({ color: p.color, role: p.role })
								}
							>
								{p.label}
							</button>
						);
					})}
					<span class="board-filter__palette-spacer" />
					<span class="board-filter__palette-label">Tool</span>
					<button
						type="button"
						class="board-filter__palette-piece board-filter__palette-tool"
						classList={{
							"board-filter__palette-piece--selected":
								selectedPalette() === "delete",
						}}
						onClick={() => handlePaletteClick("delete")}
					>
						<CloseIcon size={16} />
					</button>
				</div>
			</div>

			<div class="board-filter__options">
				<CheckboxRow
					checked={oo()}
					onChange={(checked) => {
						setOo(checked);
						if (mode() === "exact") setMode("mask");
						emitChange();
					}}
					label="O-O"
				/>
				<CheckboxRow
					checked={ooo()}
					onChange={(checked) => {
						setOoo(checked);
						if (mode() === "exact") setMode("mask");
						emitChange();
					}}
					label="O-O-O"
				/>
				<CheckboxRow
					checked={ep()}
					onChange={(checked) => {
						setEp(checked);
						if (mode() === "exact") setMode("mask");
						emitChange();
					}}
					label="En passant"
				/>
			</div>

			<div class="board-filter__copy">
				<SelectField<BoardWindow>
					options={boardWindows().filter((w) => w.label.startsWith("game-"))}
					optionValue={(w) => w.label}
					optionTextValue={(w) => w.title}
					optionLabel={(w) => w.title}
					placeholder="-- Select board --"
					value={selectedBoard()}
					onChange={(b) => setSelectedWindow(b ? b.label : "")}
					ariaLabel="Select board"
				/>
				<Button
					variant="default"
					disabled={!selectedWindow()}
					onClick={handleCopyBoard}
				>
					Copy Board
				</Button>
			</div>

			<div class="board-filter__actions">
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
