import type { JSX } from "solid-js";
import { For, Index, onCleanup, Show } from "solid-js";
import { PIECE_KEYS, resolvePieceUrls } from "./assets";
import { createBoardState } from "./boardState";
import { type ConfigStore, createConfigStore } from "./configStore";
import { write as fenWrite } from "./fen";
import { type BoardApi, createInteraction } from "./interaction";
import {
	FILES,
	fileOf,
	isDarkSquare,
	rankOf,
	SQUARES,
	squareTransform,
} from "./squares";
import type { BoardConfig, Square } from "./types";
import "./chessboard.css";

export interface BoardProps {
	/**
	 * Board configuration. Pass a Solid store proxy or a signal-backed
	 * accessor for reactivity; a plain object is read once (see README).
	 */
	config: BoardConfig;
	/**
	 * Receives the component's imperative API handle (`cycleNext`,
	 * `cancelMove`) once mounted.
	 */
	ref?: (api: BoardApi) => void;
}

/** CSS custom properties carrying resolved asset URLs/colors into the stylesheet. */
function assetVars(config: ConfigStore): JSX.CSSProperties {
	const assets = config.assets;
	const vars: Record<string, string> = {};
	const urls = resolvePieceUrls(assets);
	for (const key of PIECE_KEYS) {
		const url = urls[key];
		if (url) vars[`--scg-piece-${key}`] = `url("${url}")`;
	}
	if (assets.boardBackground) {
		vars["--scg-board-bg"] = `url("${assets.boardBackground}")`;
		vars["--scg-board-bg-size"] = assets.boardBackgroundSize ?? "cover";
		// Don't paint checker squares over a full-board photo.
		vars["--scg-board-dark"] = "transparent";
	} else {
		if (assets.lightSquareColor) {
			vars["--scg-board-light"] = assets.lightSquareColor;
		}
		if (assets.darkSquareColor) {
			vars["--scg-board-dark"] = assets.darkSquareColor;
		}
	}
	return vars;
}

/**
 * SolidJS chess board component — a clean-room chessground replacement.
 *
 * Rendering: 64 stable square elements and per-square keyed piece elements,
 * positioned with percentage transforms derived from `orientation`. Input
 * (cg mode) supports selection, click-click moves and drag & drop; moves are
 * applied optimistically and emitted as intents for the host.
 */
export function Board(props: BoardProps) {
	const { config, setPatch } = createConfigStore(() => props.config);
	const state = createBoardState(config);
	let boardEl: HTMLDivElement | undefined;
	const interaction = createInteraction(config, state, () => boardEl);

	props.ref?.({
		set: setPatch,
		getFen: () => fenWrite(state.pieces),
		move: (orig, dest, promotion) =>
			state.applyProgrammaticMove(orig, dest, promotion),
		cycleNext: interaction.cycleNext,
		cancelMove: interaction.cancelMove,
	});

	const isLastMove = (sq: Square): boolean => {
		const lastMove = config.lastMove;
		return lastMove !== undefined && (lastMove[0] === sq || lastMove[1] === sq);
	};

	return (
		<div
			class="scg-wrap"
			data-input-mode={config.inputMode}
			data-orientation={config.orientation}
		>
			<div
				class="scg-board"
				ref={boardEl}
				onPointerDown={interaction.onPointerDown}
				onContextMenu={interaction.onContextMenu}
				style={assetVars(config)}
			>
				<Index each={SQUARES}>
					{(sq) => {
						const file = fileOf(sq());
						const rank = rankOf(sq());
						return (
							<div
								class="scg-square"
								data-square={sq()}
								classList={{
									dark: isDarkSquare(file, rank),
									"last-move": config.highlight.lastMove && isLastMove(sq()),
									check: config.highlight.check && state.checkSquare() === sq(),
									selected: interaction.selected() === sq(),
									dest: interaction.showDest(sq()) && !state.pieces[sq()],
									capture: interaction.showDest(sq()) && !!state.pieces[sq()],
									"drag-over-dest": interaction.dragOverDest() === sq(),
									"heumas-dest": interaction.heumasPreviewDest() === sq(),
									"heumas-source": interaction.heumasPreviewSource() === sq(),
									"heumas-lifted": interaction.heumasLiftedSquare() === sq(),
								}}
								style={{
									transform: squareTransform(config.orientation, file, rank),
								}}
							/>
						);
					}}
				</Index>
				<Show when={config.coordinates}>
					<div class="scg-coords files">
						<For each={FILES}>
							{(_file, i) => (
								<span
									classList={{
										dark: isDarkSquare(
											config.orientation === "white" ? i() : 7 - i(),
											0,
										),
									}}
								>
									{config.orientation === "white" ? FILES[i()] : FILES[7 - i()]}
								</span>
							)}
						</For>
					</div>
					<div class="scg-coords ranks">
						<For each={FILES}>
							{(_file, i) => (
								<span
									classList={{
										dark: isDarkSquare(
											0,
											config.orientation === "white" ? 7 - i() : i(),
										),
									}}
								>
									{config.orientation === "white" ? 8 - i() : 1 + i()}
								</span>
							)}
						</For>
					</div>
				</Show>
				<div class="scg-pieces">
					<For each={state.fading}>
						{(f) => (
							<div
								class={`scg-piece ${f.piece.color} ${f.piece.role} fading`}
								data-square={f.square}
								style={{
									transform: squareTransform(
										config.orientation,
										fileOf(f.square),
										rankOf(f.square),
									),
								}}
							/>
						)}
					</For>
					<For each={state.views}>
						{(view) => (
							<div
								ref={(el) => {
									state.pieceEls.set(view.id, el);
									onCleanup(() => state.pieceEls.delete(view.id));
								}}
								class={`scg-piece ${view.piece.color} ${view.piece.role}`}
								data-square={view.square}
								classList={{ dragging: interaction.isDragging(view.square) }}
								style={{ transform: interaction.pieceTransform(view.square) }}
							/>
						)}
					</For>
					<Show when={interaction.ghostSquare()}>
						{(sq) => (
							<Show when={state.pieces[sq()]}>
								{(piece) => (
									<div
										class={`scg-piece ${piece().color} ${piece().role} ghost`}
										data-square={sq()}
										style={{
											transform: squareTransform(
												config.orientation,
												fileOf(sq()),
												rankOf(sq()),
											),
										}}
									/>
								)}
							</Show>
						)}
					</Show>
				</div>
			</div>
		</div>
	);
}
