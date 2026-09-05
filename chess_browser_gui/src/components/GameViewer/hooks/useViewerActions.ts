import { useAction } from "../../../actions";
import type { GameViewerConfigStoreValue } from "../../../stores/gameViewerConfigStore";

/** Engine-pane keyboard/menu actions. Pure configStore manipulation —
 * the eval engine reacts to these flags on its own. */
export function useEnginePaneActions(configStore: GameViewerConfigStoreValue) {
	const closePane = () => {
		configStore.setEngineRequestedEnabled(false);
		configStore.setLatestEngineInfo(null);
		configStore.setEnginePaneOpen(false);
	};

	useAction({
		id: "engine.open-pane",
		run: () => configStore.setEnginePaneOpen(true),
	});
	useAction({ id: "engine.close-pane", run: closePane });
	useAction({
		id: "engine.toggle-pane",
		run: () => {
			if (configStore.showEnginePane()) {
				closePane();
			} else {
				configStore.setEnginePaneOpen(true);
			}
		},
	});
	useAction({
		id: "engine.enable",
		run: () => {
			configStore.setEnginePaneOpen(true);
			configStore.setEngineRequestedEnabled(true);
		},
	});
	useAction({
		id: "engine.disable",
		run: () => configStore.setEngineRequestedEnabled(false),
	});
	const adjustEngineLines = (delta: number) => {
		if (!configStore.engineRequestedEnabled()) return;
		const info = configStore.latestEngineInfo();
		if (!info || info.status === "stopped" || !info.supportsMultiPv) return;
		configStore.setLines((lines) => Math.max(1, Math.min(12, lines + delta)));
	};
	useAction({ id: "engine.increase-lines", run: () => adjustEngineLines(1) });
	useAction({ id: "engine.decrease-lines", run: () => adjustEngineLines(-1) });
	useAction({
		id: "engine.toggle",
		run: (ctx) => {
			const requested = (ctx as { enabled?: boolean } | undefined)?.enabled;
			const enabled = requested ?? !configStore.engineRequestedEnabled();
			if (enabled) {
				configStore.setEnginePaneOpen(true);
				configStore.setEngineRequestedEnabled(true);
			} else {
				configStore.setEngineRequestedEnabled(false);
			}
		},
	});
}

/** Viewer display toggles: board flip, drawing shapes, nav-button override
 * (Esc-style local toggle over the config default) and the clock options. */
export function useDisplayActions(
	configStore: GameViewerConfigStoreValue,
	options: { toggleNavButtons: () => void },
) {
	useAction({
		id: "board.flip",
		run: () =>
			configStore.setBoardOrientation((o) =>
				o === "white" ? "black" : "white",
			),
	});
	useAction({
		id: "board.toggle-drawings",
		run: () => configStore.setShowDrawingShapes((v) => !v),
	});
	useAction({ id: "board.toggle-nav", run: options.toggleNavButtons });
	useAction({
		id: "game.toggle-clocks-hidden",
		run: () => configStore.setClocksHidden((v) => !v),
	});
	useAction({
		id: "game.toggle-clocks-seconds",
		run: () => configStore.setClocksShowSeconds((v) => !v),
	});
	useAction({
		id: "game.toggle-clocks-fractional",
		run: () => configStore.setClocksShowFractional((v) => !v),
	});
}
