import { createEffect, createSignal, onCleanup, untrack } from "solid-js";
import {
	engineContinue,
	enginePause,
	engineSetPosition,
	engineStart,
	engineStop,
} from "../commands";
import type { EngineConfig, EngineInfo } from "../types";

export interface UseEngineAnalysisOptions {
	label: () => string | null;
	fen: () => string;
	engine: () => EngineConfig | null;
	maxDepth: () => number;
	stopAtMaxDepth: () => boolean;
	lines: () => number;
	onInfo?: (info: EngineInfo) => void;
}

export function useEngineAnalysis(options: UseEngineAnalysisOptions) {
	const [enabled, setEnabled] = createSignal(false);
	const [info, setInfo] = createSignal<EngineInfo | null>(null);
	const [startError, setStartError] = createSignal<string | null>(null);

	createEffect(() => {
		if (!enabled()) return;
		const label = options.label();
		const engine = options.engine();
		if (!label || !engine) return;
		const maxDepth = options.maxDepth();
		const stopAtMaxDepth = options.stopAtMaxDepth();
		const lines = options.lines();
		const fen = untrack(() => options.fen());
		const config = {
			...engine,
			settings: { ...engine.settings, multiPv: Math.max(1, lines) },
		};
		setInfo(null);
		const handleInfo = (next: EngineInfo) => {
			setInfo(next);
			options.onInfo?.(next);
		};
		engineStart(label, config, fen, maxDepth, stopAtMaxDepth, handleInfo).catch(
			(e) => {
				setStartError(extractEngineError(e));
				setEnabled(false);
			},
		);
	});

	createEffect(() => {
		if (!enabled()) return;
		const label = options.label();
		if (!label) return;
		const fen = options.fen();
		if (!fen) return;
		setInfo(null);
		engineSetPosition(label, fen).catch(() => {});
	});

	const toggleEnabled = (next: boolean) => {
		if (!next) {
			setEnabled(false);
			setInfo(null);
			const label = options.label();
			if (label) engineStop(label).catch(() => {});
			return;
		}
		setStartError(null);
		setEnabled(true);
	};

	const continueAnalysis = () => {
		const label = options.label();
		if (label) engineContinue(label).catch(() => {});
	};

	const pauseAnalysis = () => {
		const label = options.label();
		if (label) enginePause(label).catch(() => {});
	};

	onCleanup(() => {
		const label = options.label();
		if (label) engineStop(label).catch(() => {});
	});

	return {
		enabled,
		info,
		startError,
		toggleEnabled,
		pauseAnalysis,
		continueAnalysis,
	};
}

function extractEngineError(e: unknown): string | null {
	if (e != null && typeof e === "object") {
		const obj = e as Record<string, unknown>;
		if (typeof obj.message === "string") return obj.message;
	}
	return String(e);
}
