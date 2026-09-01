import { onCleanup, onMount } from "solid-js";
import { createStore } from "solid-js/store";
import { render } from "solid-js/web";
import {
	Board,
	type BoardApi,
	createMockSuggester,
	readFen,
	SQUARES,
} from "../../src/index";
import type { BoardConfig, Dests } from "../../src/types";
import "./demo.css";

const START_FEN = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

/**
 * Mock legality for the heumas feel-demo: every piece may move anywhere
 * except onto its own pieces, so capture-first ranking stays meaningful.
 * Ranking drifts as optimistic moves accumulate — the demo has no host echo.
 */
function demoDests(): Dests {
	const board = readFen(START_FEN);
	const dests: Dests = new Map();
	for (const sq of SQUARES) {
		const piece = board[sq];
		if (!piece) continue;
		dests.set(
			sq,
			SQUARES.filter((t) => t !== sq && board[t]?.color !== piece.color),
		);
	}
	return dests;
}

const mockSuggest = createMockSuggester(demoDests);

let api: BoardApi | undefined;

function App() {
	const [config, setConfig] = createStore<BoardConfig>({
		fen: START_FEN,
		orientation: "white",
		turnColor: "white",
		viewOnly: false,
		coordinates: true,
		disableContextMenu: false,
		highlight: { lastMove: true, check: true },
		animation: { enabled: true, duration: 200 },
		movable: { free: true, color: "both" },
		draggable: { enabled: true, showGhost: true },
		selectable: { enabled: true },
		inputMode: "cg",
		heumas: { suggest: mockSuggest },
		drawable: {
			enabled: true,
			// Host-owned overlays: previous-move + three engine suggestions
			// with a declining opacity ramp (multipv rank order).
			autoShapes: [
				{ orig: "e2", dest: "e4", brush: "lastMove" },
				{ orig: "g1", dest: "f3", brush: "engine", opacity: 0.9 },
				{ orig: "b1", dest: "c3", brush: "engine", opacity: 0.55 },
				{ orig: "d2", dest: "d4", brush: "engine", opacity: 0.3 },
			],
		},
		assets: {
			pieceSet: "merida",
			pieceSetExtension: "svg",
			boardBackground: "/boards/wood.jpg",
		},
	});

	let counter: HTMLSpanElement | undefined;

	onMount(() => {
		const layer = document.querySelector(".scg-pieces");
		if (!layer || !counter) return;
		let live = layer.childElementCount;
		const update = () => {
			if (counter) counter.textContent = String(live);
		};
		update();
		const observer = new MutationObserver((mutations) => {
			for (const m of mutations) {
				live += m.addedNodes.length - m.removedNodes.length;
			}
			update();
		});
		observer.observe(layer, { childList: true });
		onCleanup(() => observer.disconnect());
	});

	return (
		<main class="demo">
			<h1>solid-chessboard</h1>
			<p class="hint">Phase 1 — static board &amp; reactive pieces</p>
			<div class="controls">
				<label class="fen">
					FEN
					<input
						type="text"
						value={config.fen}
						onInput={(e) => setConfig("fen", e.currentTarget.value)}
					/>
				</label>
				<button
					type="button"
					onClick={() =>
						setConfig("orientation", (o) => (o === "white" ? "black" : "white"))
					}
				>
					Flip ({config.orientation})
				</button>
				<label class="toggle">
					<input
						type="checkbox"
						checked={config.coordinates ?? true}
						onChange={(e) => setConfig("coordinates", e.currentTarget.checked)}
					/>
					Coordinates
				</label>
				<label class="toggle">
					<input
						type="checkbox"
						checked={config.inputMode === "heumas"}
						onChange={(e) =>
							setConfig("inputMode", e.currentTarget.checked ? "heumas" : "cg")
						}
					/>
					Heumas mode
				</label>
				<button
					type="button"
					onClick={() => api?.cycleNext()}
					disabled={config.inputMode !== "heumas"}
					title="Cycle suggestion (right-click on the board in heumas mode)"
				>
					Cycle suggestion
				</button>
			</div>
			<div class="board">
				<Board config={config} ref={(a) => (api = a)} />
			</div>
			<p class="debug">
				Piece elements mounted: <span ref={counter}>0</span> — editing the FEN
				must only change this count when pieces are actually added or removed,
				never on moves. In heumas mode: tap plays the best suggestion, hold
				previews it, right-click cycles. Right-drag draws arrows over the dashed
				engine/last-move overlays; re-drawing an overlay square does not erase
				it.
			</p>
		</main>
	);
}

const root = document.getElementById("root");
if (root) render(() => <App />, root);
