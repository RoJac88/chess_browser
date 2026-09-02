import type { JSX } from "solid-js";
import { For, Index, onCleanup, Show } from "solid-js";
import { PIECE_KEYS, resolvePieceUrls } from "./assets";
import { createBoardState } from "./boardState";
import { type ConfigStore, createConfigStore } from "./configStore";
import {
	arrowAttrs,
	brushOf,
	circleAttrs,
	customSvgTransform,
	isCustomSvgShape,
	resolveBrushes,
} from "./drawable";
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
import type { BoardConfig, Color, DrawBrush, DrawShape, Square } from "./types";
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

/** A drawable shape rendered in the 8×8 user-unit SVG overlay. */
function ShapeElement(props: {
	shape: DrawShape;
	orientation: Color;
	current: boolean;
	brushes: Record<string, DrawBrush>;
}) {
	const isArrow = () =>
		props.shape.dest !== undefined && props.shape.dest !== props.shape.orig;
	// Brush colors are CSS custom property references (or concrete colors from
	// per-shape/host overrides); SVG presentation attributes cannot hold
	// var(), so the color is applied as an inline style.
	const stroke = () => brushOf(props.shape, props.brushes).color;
	// Custom-svg shapes render as a positioned 0–100-unit box — chessground's
	// custom-svg convention (see `customSvgTransform`). `overflow: visible`
	// lets content poke outside the box (badges hang off the square's top
	// edge by design).
	return (
		<Show
			when={isCustomSvgShape(props.shape)}
			fallback={
				<Show
					when={isArrow()}
					fallback={
						<circle
							{...circleAttrs(
								props.shape,
								props.orientation,
								props.current,
								props.brushes,
							)}
							style={{ stroke: stroke() }}
						/>
					}
				>
					<line
						{...arrowAttrs(
							props.shape,
							props.orientation,
							props.current,
							props.brushes,
						)}
						stroke-linecap="round"
						style={{ stroke: stroke() }}
					/>
				</Show>
			}
		>
			<g transform={customSvgTransform(props.shape.orig, props.orientation)}>
				<svg
					width="1"
					height="1"
					viewBox="0 0 100 100"
					style={{ overflow: "visible" }}
					innerHTML={props.shape.customSvg}
				/>
			</g>
		</Show>
	);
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
	// Brush table with the host's `drawable.brushes` overrides applied; both
	// the arrowhead markers and every shape render from this.
	const brushes = () => resolveBrushes(config.drawable?.brushes);

	props.ref?.({
		set: setPatch,
		getFen: () => fenWrite(state.pieces),
		move: (orig, dest, promotion) =>
			state.applyProgrammaticMove(orig, dest, promotion),
		cycleNext: interaction.cycleNext,
		cancelMove: interaction.cancelMove,
		reset: () => {
			interaction.cancelMove();
			state.setFromFen(config.fen, { fadeCaptures: false, duration: 0 });
		},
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
					<Show
						when={
							(config.drawable?.visible ?? true) &&
							((config.drawable?.autoShapes?.length ?? 0) > 0 ||
								interaction.drawableShapes().length > 0 ||
								interaction.drawableCurrent() !== undefined)
						}
					>
						<svg class="scg-shapes" viewBox="-4 -4 8 8" aria-hidden="true">
							<defs>
								<For each={Object.entries(brushes())}>
									{([name, brush]) => (
										<marker
											id={`scg-arrowhead-${name}`}
											orient="auto"
											overflow="visible"
											markerWidth={4}
											markerHeight={4}
											refX={2.05}
											refY={2}
										>
											<path d="M0,0 V4 L3,2 Z" style={{ fill: brush.color }} />
										</marker>
									)}
								</For>
							</defs>
							<g class="scg-auto-shapes">
								<For each={config.drawable?.autoShapes}>
									{(shape) =>
										isCustomSvgShape(shape) ? undefined : (
											<ShapeElement
												shape={shape}
												orientation={config.orientation}
												current={false}
												brushes={brushes()}
											/>
										)
									}
								</For>
							</g>
							<g class="scg-user-shapes">
								<For each={interaction.drawableShapes()}>
									{(shape) =>
										isCustomSvgShape(shape) ? undefined : (
											<ShapeElement
												shape={shape}
												orientation={config.orientation}
												current={false}
												brushes={brushes()}
											/>
										)
									}
								</For>
								<Show when={interaction.drawableCurrent()}>
									{(cur) => (
										<ShapeElement
											shape={{
												orig: cur().orig,
												dest: cur().dest,
												brush: cur().brush,
											}}
											orientation={config.orientation}
											current={true}
											brushes={brushes()}
										/>
									)}
								</Show>
							</g>
							<g class="scg-custom-shapes">
								<For
									each={[
										...(config.drawable?.autoShapes ?? []),
										...interaction.drawableShapes(),
									].filter(isCustomSvgShape)}
								>
									{(shape) => (
										<ShapeElement
											shape={shape}
											orientation={config.orientation}
											current={false}
											brushes={brushes()}
										/>
									)}
								</For>
							</g>
						</svg>
					</Show>
				</div>
			</div>
		</div>
	);
}
