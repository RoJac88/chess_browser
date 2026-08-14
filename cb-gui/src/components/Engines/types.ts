export interface EngineSettings {
	threads: string;
	hash: string;
	multiPv: string;
	moveOverhead: string;
	ponder: boolean;
	ownBook: boolean;
	limitStrength: boolean;
}

export interface Engine {
	id: number;
	name: string;
	path: string;
	settings: EngineSettings;
}

export const DEFAULT_ENGINE_SETTINGS: EngineSettings = {
	threads: "4",
	hash: "128",
	multiPv: "1",
	moveOverhead: "10",
	ponder: false,
	ownBook: true,
	limitStrength: false,
};
