import type { BoardConfig, ResolvedBoardConfig } from "./types";

/**
 * Resolved defaults for every optional `BoardConfig` field, matching
 * chessground's internal defaults.
 */
export const DEFAULT_BOARD_CONFIG = {
	orientation: "white",
	turnColor: "white",
	viewOnly: false,
	coordinates: true,
	disableContextMenu: false,
	autoCastle: true,
	inputMode: "cg",
	highlight: { lastMove: true, check: true },
	animation: { enabled: true, duration: 200 },
	movable: { free: false, showDests: true },
	draggable: {
		enabled: true,
		distance: 3,
		showGhost: true,
		deleteOnDropOff: false,
	},
	selectable: { enabled: true },
	assets: {},
} as const;

/** Heumas mode defaults (see `HeumasConfig`). */
export const HEUMAS_MAX_SUGGESTIONS = 5;
export const HEUMAS_HOLD_THRESHOLD_MS = 150;

/**
 * Merges `config` over `DEFAULT_BOARD_CONFIG` into a fully-resolved shape.
 *
 * Omitted optional subfields fall back to their defaults; fields without
 * defaults (`lastMove`, `check`, `movable.dests`, `events`, ...) keep an
 * explicit `undefined` when absent, which is meaningful for consumers.
 */
export function normalizeConfig(config: BoardConfig): ResolvedBoardConfig {
	const d = DEFAULT_BOARD_CONFIG;
	return {
		fen: config.fen,
		orientation: config.orientation ?? d.orientation,
		turnColor: config.turnColor ?? d.turnColor,
		viewOnly: config.viewOnly ?? d.viewOnly,
		coordinates: config.coordinates ?? d.coordinates,
		disableContextMenu: config.disableContextMenu ?? d.disableContextMenu,
		autoCastle: config.autoCastle ?? d.autoCastle,
		inputMode: config.inputMode ?? d.inputMode,
		highlight: {
			lastMove: config.highlight?.lastMove ?? d.highlight.lastMove,
			check: config.highlight?.check ?? d.highlight.check,
		},
		animation: {
			enabled: config.animation?.enabled ?? d.animation.enabled,
			duration: config.animation?.duration ?? d.animation.duration,
		},
		movable: {
			free: config.movable?.free ?? d.movable.free,
			color: config.movable?.color,
			dests: config.movable?.dests,
			showDests: config.movable?.showDests ?? d.movable.showDests,
			events: config.movable?.events,
		},
		draggable: {
			enabled: config.draggable?.enabled ?? d.draggable.enabled,
			distance: config.draggable?.distance ?? d.draggable.distance,
			showGhost: config.draggable?.showGhost ?? d.draggable.showGhost,
			deleteOnDropOff:
				config.draggable?.deleteOnDropOff ?? d.draggable.deleteOnDropOff,
		},
		selectable: {
			enabled: config.selectable?.enabled ?? d.selectable.enabled,
		},
		assets: { ...config.assets },
		lastMove: config.lastMove,
		check: config.check,
		moveUci: config.moveUci,
		heumas: config.heumas,
		drawable: config.drawable,
		events: config.events,
	};
}
