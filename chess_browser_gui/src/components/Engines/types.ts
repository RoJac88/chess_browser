import type { EngineConfig, EngineSettings } from "../../commands";

export type { EngineConfig, EngineSettings };

export interface Engine extends EngineConfig {
	id: number;
}

export const DEFAULT_ENGINE_SETTINGS: EngineSettings = {
	threads: 4,
	hash: 128,
	multiPv: 1,
	moveOverhead: 10,
	ponder: false,
	ownBook: true,
	limitStrength: false,
};
