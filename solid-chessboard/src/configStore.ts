import { createEffect } from "solid-js";
import { createStore, reconcile, type Store } from "solid-js/store";
import { normalizeConfig } from "./defaults";
import type { BoardConfig, ResolvedBoardConfig } from "./types";

/** Fully-resolved, reactive board configuration. */
export type ConfigStore = Store<ResolvedBoardConfig>;

export interface ConfigStoreWithPatch {
	config: ConfigStore;
	/**
	 * Applies a config patch imperatively (chessground `api.set` parity).
	 * Overlays the internal config until the next reactive props update wins.
	 */
	setPatch: (patch: BoardConfig) => void;
}

/**
 * Creates the board's internal config store from the host-provided config.
 *
 * The config is read once to build the initial state, then kept in sync by an
 * effect: any reactive change in the provided config (a Solid store proxy, a
 * signal-backed accessor, or a replaced object) is normalized and diffed in
 * with `reconcile`, so untouched branches keep their identity.
 */
export function createConfigStore(
	config: () => BoardConfig,
): ConfigStoreWithPatch {
	const [state, setState] = createStore<ResolvedBoardConfig>(
		normalizeConfig(config()),
	);
	createEffect(() => {
		setState(reconcile(normalizeConfig(config())));
	});
	const setPatch = (patch: BoardConfig): void => {
		setState(reconcile(normalizeConfig({ ...state, ...patch })));
	};
	return { config: state, setPatch };
}
