import type { Color, Piece, Role, Square } from "solid-chessboard";
import { createEffect, createMemo, createSignal, onMount } from "solid-js";
import { useAction } from "../../actions";
import { events } from "../../bindings";
import { listBoardStates } from "../../commands";
import { EMPTY_FEN } from "../../lib/chess/fen";
import { useTauriEvent } from "../../lib/composables";
import type {
	BoardEditorApi,
	BoardEditorChange,
} from "../BoardEditor/BoardEditor";
import { BoardEditor } from "../BoardEditor/BoardEditor";
import { Button } from "../ui/Button";
import { SelectField } from "../ui/SelectField";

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
	onChange: (output: BoardFilterOutput | null) => void;
	initialBoard?: BoardFilterOutput | null;
}

function piecesToList(pieces: Record<Square, Piece>) {
	return Object.entries(pieces).map(([square, piece]) => ({
		piece: piece.role,
		color: piece.color,
		square,
	}));
}

export function BoardFilter(props: BoardFilterProps) {
	const [mode, setMode] = createSignal<"exact" | "mask">("mask");
	const [boardWindows, setBoardWindows] = createSignal<BoardWindow[]>([]);
	const [selectedWindow, setSelectedWindow] = createSignal("");
	let editorApi: BoardEditorApi | null = null;

	const gameWindows = createMemo(() =>
		boardWindows().filter((w) => w.label.startsWith("game-")),
	);

	const selectedBoard = createMemo(
		() => gameWindows().find((w) => w.label === selectedWindow()) ?? null,
	);

	// Default to the first open game board whenever the selection is empty or
	// stale (initial load and every board-states-changed refresh).
	createEffect(() => {
		const windows = gameWindows();
		if (!windows.some((w) => w.label === selectedWindow())) {
			setSelectedWindow(windows[0]?.label ?? "");
		}
	});

	/** A freshly loaded full position anchors exact search until edited. */
	function handleEditorChange(change: BoardEditorChange) {
		if (change.kind === "load") {
			setMode("exact");
			props.onChange({ mode: "exact", fen: change.fen });
			return;
		}
		setMode("mask");
		const pieces = piecesToList(change.pieces);
		props.onChange(pieces.length > 0 ? { mode: "mask", pieces } : null);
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

	useTauriEvent(events.boardStatesChanged, () => void refreshBoardWindows());

	async function handleCopyBoard() {
		const sw = selectedWindow();
		if (!sw) return;
		const win = boardWindows().find((w) => w.label === sw);
		if (!win) return;
		editorApi?.loadFen(win.fen);
	}

	onMount(() => {
		refreshBoardWindows();

		const initial = props.initialBoard;
		if (initial?.mode === "exact" && initial.fen) {
			// The editor's load event anchors exact mode and emits the output.
			editorApi?.loadFen(initial.fen);
		} else if (
			initial?.mode === "mask" &&
			initial.pieces &&
			initial.pieces.length > 0
		) {
			// pieces arrive as plain strings from the persisted filter payload; values are produced by this component
			const map: Record<Square, Piece> = {};
			for (const p of initial.pieces) {
				map[p.square] = {
					color: p.color as Color,
					role: p.piece as Role,
				};
			}
			setMode("mask");
			editorApi?.setPieces(map);
		} else {
			props.onChange(null);
		}
	});

	useAction({
		id: "board-filter.clear-palette",
		run: () => editorApi?.clearToolSelection(),
		preventDefault: false,
	});

	return (
		<div class="board-filter">
			<div
				class="board-filter__mode-indicator"
				classList={{
					"board-filter__mode-indicator--exact": mode() === "exact",
					"board-filter__mode-indicator--mask": mode() !== "exact",
				}}
			>
				{mode() === "exact" ? "Exact position search" : "Mask search"}
			</div>

			<BoardEditor
				initialFen={EMPTY_FEN}
				onChange={handleEditorChange}
				ref={(api) => (editorApi = api)}
			/>

			<div class="board-filter__copy">
				<SelectField<BoardWindow>
					options={gameWindows()}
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
					Copy board
				</Button>
			</div>
		</div>
	);
}
