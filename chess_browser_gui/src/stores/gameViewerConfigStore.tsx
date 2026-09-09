import {
	type Accessor,
	createContext,
	createEffect,
	createMemo,
	createSignal,
	type JSX,
	type Setter,
	useContext,
} from "solid-js";
import { events } from "../bindings";
import type {
	BoardBehaviorConfig,
	Config,
	ConfigPatch,
	EngineConfig,
	EngineInfo,
	GameViewerConfig,
	LastMoveHighlight,
	MoveInputMode,
	NotationStyle,
} from "../commands";
import { useTauriEvent } from "../lib/composables";
import { useConfig } from "./configStore";

export interface GameViewerConfigStoreValue {
	enginesList: Accessor<EngineConfig[]>;
	setEnginesList: Setter<EngineConfig[]>;
	selectedEngineIndex: Accessor<number | null>;
	setSelectedEngineIndex: Setter<number | null>;
	selectedEngine: Accessor<EngineConfig | null>;
	maxDepth: Accessor<number>;
	setMaxDepth: Setter<number>;
	stopAtMaxDepth: Accessor<boolean>;
	setStopAtMaxDepth: Setter<boolean>;
	writeEvalPolicy: Accessor<string | null>;
	setWriteEvalPolicy: Setter<string | null>;
	lines: Accessor<number>;
	setLines: Setter<number>;
	latestEngineInfo: Accessor<EngineInfo | null>;
	setLatestEngineInfo: Setter<EngineInfo | null>;

	showDests: Accessor<boolean>;
	setShowDests: Setter<boolean>;
	draggable: Accessor<boolean>;
	setDraggable: Setter<boolean>;
	highlightLastMove: Accessor<boolean>;
	setHighlightLastMove: Setter<boolean>;
	highlightCheck: Accessor<boolean>;
	setHighlightCheck: Setter<boolean>;
	showCoordinates: Accessor<boolean>;
	setShowCoordinates: Setter<boolean>;
	showEngineArrows: Accessor<boolean>;
	setShowEngineArrows: Setter<boolean>;
	showMoveAnnotations: Accessor<boolean>;
	setShowMoveAnnotations: Setter<boolean>;
	lastMoveHighlight: Accessor<LastMoveHighlight>;
	setLastMoveHighlight: Setter<LastMoveHighlight>;
	animationDuration: Accessor<number>;
	setAnimationDuration: Setter<number>;
	boardOrientation: Accessor<"white" | "black">;
	setBoardOrientation: Setter<"white" | "black">;
	showDrawingShapes: Accessor<boolean>;
	setShowDrawingShapes: Setter<boolean>;

	mouseWheelMode: Accessor<"mainline" | "prompt" | "none">;
	setMouseWheelMode: Setter<"mainline" | "prompt" | "none">;
	showNavButtons: Accessor<boolean>;
	setShowNavButtons: Setter<boolean>;
	clockPaneMode: Accessor<"always" | "when_available" | "never">;
	setClockPaneMode: Setter<"always" | "when_available" | "never">;
	enginePaneMode: Accessor<"always" | "when_available" | "never">;
	setEnginePaneMode: Setter<"always" | "when_available" | "never">;
	enginePaneOpen: Accessor<boolean | null>;
	setEnginePaneOpen: Setter<boolean | null>;
	gameHasEvalTags: Accessor<boolean>;
	setGameHasEvalTags: Setter<boolean>;
	engineRequestedEnabled: Accessor<boolean>;
	setEngineRequestedEnabled: Setter<boolean>;
	clocksHidden: Accessor<boolean>;
	setClocksHidden: Setter<boolean>;
	clocksShowSeconds: Accessor<boolean>;
	setClocksShowSeconds: Setter<boolean>;
	clocksShowFractional: Accessor<boolean>;
	setClocksShowFractional: Setter<boolean>;
	autoplayIntervalMs: Accessor<number>;
	setAutoplayIntervalMs: Setter<number>;
	notationStyle: Accessor<NotationStyle>;
	setNotationStyle: Setter<NotationStyle>;
	moveInput: Accessor<MoveInputMode>;
	setMoveInput: Setter<MoveInputMode>;
	isPlaying: Accessor<boolean>;
	setIsPlaying: Setter<boolean>;

	showEnginePane: Accessor<boolean>;
}

const GameViewerConfigContext = createContext<GameViewerConfigStoreValue>();

export function useGameViewerConfig(): GameViewerConfigStoreValue {
	const ctx = useContext(GameViewerConfigContext);
	if (!ctx)
		throw new Error(
			"useGameViewerConfig must be used within a GameViewerConfigProvider",
		);
	return ctx;
}

export function createGameViewerConfigStore(): GameViewerConfigStoreValue {
	const [enginesList, setEnginesList] = createSignal<EngineConfig[]>([]);
	const [selectedEngineIndex, setSelectedEngineIndex] = createSignal<
		number | null
	>(null);
	const [maxDepth, setMaxDepth] = createSignal(18);
	const [stopAtMaxDepth, setStopAtMaxDepth] = createSignal(true);
	const [writeEvalPolicy, setWriteEvalPolicy] = createSignal<string | null>(
		null,
	);
	const [lines, setLines] = createSignal(1);
	const [latestEngineInfo, setLatestEngineInfo] =
		createSignal<EngineInfo | null>(null);

	const [showDests, setShowDests] = createSignal(true);
	const [draggable, setDraggable] = createSignal(true);
	const [highlightLastMove, setHighlightLastMove] = createSignal(true);
	const [highlightCheck, setHighlightCheck] = createSignal(true);
	const [showCoordinates, setShowCoordinates] = createSignal(true);
	const [showEngineArrows, setShowEngineArrows] = createSignal(true);
	const [showMoveAnnotations, setShowMoveAnnotations] = createSignal(true);
	const [lastMoveHighlight, setLastMoveHighlight] =
		createSignal<LastMoveHighlight>("squares");
	const [animationDuration, setAnimationDuration] = createSignal(150);
	const [boardOrientation, setBoardOrientation] = createSignal<
		"white" | "black"
	>("white");
	const [showDrawingShapes, setShowDrawingShapes] = createSignal(true);

	const [mouseWheelMode, setMouseWheelMode] = createSignal<
		"mainline" | "prompt" | "none"
	>("mainline");
	const [showNavButtons, setShowNavButtons] = createSignal(true);
	const [clockPaneMode, setClockPaneMode] = createSignal<
		"always" | "when_available" | "never"
	>("when_available");
	const [enginePaneMode, setEnginePaneMode] = createSignal<
		"always" | "when_available" | "never"
	>("always");
	const [enginePaneOpen, setEnginePaneOpen] = createSignal<boolean | null>(
		null,
	);
	const [gameHasEvalTags, setGameHasEvalTags] = createSignal(false);
	const [engineRequestedEnabled, setEngineRequestedEnabled] =
		createSignal(false);
	const [clocksHidden, setClocksHidden] = createSignal(false);
	const [clocksShowSeconds, setClocksShowSeconds] = createSignal(true);
	const [clocksShowFractional, setClocksShowFractional] = createSignal(true);
	const [autoplayIntervalMs, setAutoplayIntervalMs] = createSignal(3000);
	const [notationStyle, setNotationStyle] =
		createSignal<NotationStyle>("standard");
	const [moveInput, setMoveInput] = createSignal<MoveInputMode>("heumas");
	const [isPlaying, setIsPlaying] = createSignal(false);

	const selectedEngine = createMemo(() => {
		const index = selectedEngineIndex();
		if (index == null) return null;
		return enginesList()[index] ?? null;
	});

	const configuredShowEnginePane = createMemo(() => {
		switch (enginePaneMode()) {
			case "never":
				return false;
			case "always":
				return true;
			case "when_available":
				return selectedEngine() !== null && gameHasEvalTags();
		}
	});
	const showEnginePane = createMemo(
		() => enginePaneOpen() ?? configuredShowEnginePane(),
	);

	function applyBoardBehavior(bb: BoardBehaviorConfig | undefined) {
		if (!bb) return;
		if (bb.showDests != null) setShowDests(bb.showDests);
		if (bb.draggable != null) setDraggable(bb.draggable);
		if (bb.highlightLastMove != null)
			setHighlightLastMove(bb.highlightLastMove);
		if (bb.highlightCheck != null) setHighlightCheck(bb.highlightCheck);
		if (bb.showCoordinates != null) setShowCoordinates(bb.showCoordinates);
		if (bb.showEngineArrows != null) setShowEngineArrows(bb.showEngineArrows);
		if (bb.showMoveAnnotations != null)
			setShowMoveAnnotations(bb.showMoveAnnotations);
		if (bb.lastMoveHighlight != null)
			setLastMoveHighlight(bb.lastMoveHighlight);
	}

	function applyGameViewer(gv: GameViewerConfig | undefined, initial: boolean) {
		if (!gv) return;
		if (gv.autoplayIntervalMs != null && gv.autoplayIntervalMs > 0) {
			setAutoplayIntervalMs(gv.autoplayIntervalMs);
		}
		if (gv.clockPane) setClockPaneMode(gv.clockPane);
		if (gv.enginePane) setEnginePaneMode(gv.enginePane);
		if (gv.mouseWheel) setMouseWheelMode(gv.mouseWheel);
		if (gv.showNavigationButtons != null)
			setShowNavButtons(gv.showNavigationButtons);
		if (gv.notationStyle) setNotationStyle(gv.notationStyle);
		if (gv.moveInput) setMoveInput(gv.moveInput);
		if (initial && gv.boardOrientation && gv.boardOrientation !== "last_used") {
			setBoardOrientation(gv.boardOrientation);
		} else if (
			!initial &&
			gv.boardOrientation &&
			gv.boardOrientation !== "last_used"
		) {
			setBoardOrientation(gv.boardOrientation);
		}
	}

	/** Live-sync subset: engines, eval policy, depth. Shared by the initial
	 * load and by `config-changed` patches. */
	function applyEngineSync(
		live: {
			engines?: EngineConfig[] | null;
			writeEvalPolicy?: string | null;
			maxDepth?: number | null;
		},
		initial: boolean,
	) {
		if (initial) {
			const engines = live.engines ?? [];
			setEnginesList(engines);
			setSelectedEngineIndex(engines.length > 0 ? 0 : null);
			setWriteEvalPolicy(live.writeEvalPolicy ?? "never");
			const primaryMultiPv = engines[0]?.settings.multiPv ?? 1;
			setLines(Math.max(1, Math.min(12, primaryMultiPv)));
		} else {
			// keep live sync for engine config as well (fix stale bug)
			if (live.engines) {
				setEnginesList(live.engines);
				if (live.engines.length === 0) setSelectedEngineIndex(null);
				else if (selectedEngineIndex() == null) setSelectedEngineIndex(0);
				const primaryMultiPv = live.engines[0]?.settings.multiPv ?? 1;
				setLines(Math.max(1, Math.min(12, primaryMultiPv)));
			}
			if (live.writeEvalPolicy) setWriteEvalPolicy(live.writeEvalPolicy);
			if (live.maxDepth != null && live.maxDepth > 0)
				setMaxDepth(live.maxDepth);
		}
	}

	function applyConfig(config: Config, initial: boolean) {
		if (config.maxDepth != null && config.maxDepth > 0) {
			setMaxDepth(config.maxDepth);
		}
		applyEngineSync(config, initial);
		applyBoardBehavior(config.boardBehavior);
		applyGameViewer(config.gameViewer, initial);
		if (config.boardAnimationDuration != null)
			setAnimationDuration(config.boardAnimationDuration);
	}

	// Patches that arrive before the initial load completes; the initial
	// full-config apply may otherwise clobber them with a stale file read.
	const pendingPatches: ConfigPatch[] = [];
	let initialLoadDone = false;

	function applyLivePatch(patch: ConfigPatch) {
		applyEngineSync(patch, false);
		applyBoardBehavior(patch.boardBehavior);
		applyGameViewer(patch.gameViewer, false);
		if (patch.boardAnimationDuration != null) {
			setAnimationDuration(patch.boardAnimationDuration);
		}
	}

	// Initial apply derives from the global config store (which owns the
	// window's single config-file read); patches arriving before it are
	// drained right after.
	const globalConfig = useConfig();

	createEffect(() => {
		const config = globalConfig.config();
		if (!config || initialLoadDone) return;
		initialLoadDone = true;
		applyConfig(config, true);
		for (const patch of pendingPatches.splice(0)) applyLivePatch(patch);
	});

	useTauriEvent(events.configChanged, (rawPatch) => {
		// The generated wire shape is the deserialize phase (explicit nulls
		// clear tri-state fields); the store's Partial<Config> view has
		// always carried the same runtime semantics via spread.
		const patch = rawPatch as ConfigPatch;
		if (!initialLoadDone) {
			pendingPatches.push(patch);
			return;
		}
		applyLivePatch(patch);
	});

	return {
		enginesList,
		setEnginesList,
		selectedEngineIndex,
		setSelectedEngineIndex,
		selectedEngine,
		maxDepth,
		setMaxDepth,
		stopAtMaxDepth,
		setStopAtMaxDepth,
		writeEvalPolicy,
		setWriteEvalPolicy,
		lines,
		setLines,
		latestEngineInfo,
		setLatestEngineInfo,
		showDests,
		setShowDests,
		draggable,
		setDraggable,
		highlightLastMove,
		setHighlightLastMove,
		highlightCheck,
		setHighlightCheck,
		showCoordinates,
		setShowCoordinates,
		showEngineArrows,
		setShowEngineArrows,
		showMoveAnnotations,
		setShowMoveAnnotations,
		lastMoveHighlight,
		setLastMoveHighlight,
		animationDuration,
		setAnimationDuration,
		boardOrientation,
		setBoardOrientation,
		showDrawingShapes,
		setShowDrawingShapes,
		mouseWheelMode,
		setMouseWheelMode,
		showNavButtons,
		setShowNavButtons,
		clockPaneMode,
		setClockPaneMode,
		enginePaneMode,
		setEnginePaneMode,
		enginePaneOpen,
		setEnginePaneOpen,
		gameHasEvalTags,
		setGameHasEvalTags,
		engineRequestedEnabled,
		setEngineRequestedEnabled,
		clocksHidden,
		setClocksHidden,
		clocksShowSeconds,
		setClocksShowSeconds,
		clocksShowFractional,
		setClocksShowFractional,
		autoplayIntervalMs,
		setAutoplayIntervalMs,
		notationStyle,
		setNotationStyle,
		moveInput,
		setMoveInput,
		isPlaying,
		setIsPlaying,
		showEnginePane,
	};
}

export function GameViewerConfigProvider(props: {
	store: GameViewerConfigStoreValue;
	children: JSX.Element;
}) {
	return (
		<GameViewerConfigContext.Provider value={props.store}>
			{props.children}
		</GameViewerConfigContext.Provider>
	);
}
export const LAST_MOVE_HIGHLIGHTS: LastMoveHighlight[] = ["squares", "arrow"];

export const LAST_MOVE_HIGHLIGHT_LABELS: Record<LastMoveHighlight, string> = {
	squares: "Highlight squares",
	arrow: "Draw arrow",
};
