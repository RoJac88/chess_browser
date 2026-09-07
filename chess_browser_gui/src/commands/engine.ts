import { Channel } from "@tauri-apps/api/core";
import type { EngineInfoDto } from "../bindings";
import { commands as gen } from "../bindings";
import { fromResult } from "./error";
import type { EngineConfig, EngineHandshake, EngineInfo } from "./types";

export function engineHandshake(path: string): Promise<EngineHandshake> {
	return fromResult(gen.engineHandshake(path), { silent: true });
}

export function autodetectStockfish(): Promise<EngineConfig | null> {
	// The backend always sends the complete config (no skipped keys); the
	// fallbacks below only satisfy the frontend model's required fields.
	return fromResult(gen.autodetectStockfish(), { silent: true }).then((cfg) =>
		cfg == null
			? null
			: {
					name: cfg.name ?? "",
					path: cfg.path ?? "",
					settings: {
						threads: cfg.settings?.threads ?? 4,
						hash: cfg.settings?.hash ?? 128,
						multiPv: cfg.settings?.multiPv ?? 1,
						moveOverhead: cfg.settings?.moveOverhead ?? 10,
						ponder: cfg.settings?.ponder ?? false,
						ownBook: cfg.settings?.ownBook ?? true,
						limitStrength: cfg.settings?.limitStrength ?? false,
					},
					advanced: cfg.advanced ?? {},
				},
	);
}

export function engineStart(
	label: string,
	config: EngineConfig,
	fen: string,
	maxDepth: number,
	stopAtMaxDepth: boolean,
	onInfo: (info: EngineInfo) => void,
): Promise<void> {
	const channel = new Channel<EngineInfoDto>();
	// The payload is the backend EngineInfoDto JSON the callback type has
	// always described; the cast only narrows `status` to EngineStatus.
	channel.onmessage = (info) => onInfo(info as EngineInfo);
	return fromResult(
		gen.engineStart(label, config, fen, maxDepth, stopAtMaxDepth, channel),
		{ silent: true },
	).then(() => {});
}

export function engineSetPosition(label: string, fen: string): Promise<void> {
	return fromResult(gen.engineSetPosition(label, fen), { silent: true }).then(
		() => {},
	);
}

export function engineContinue(label: string): Promise<void> {
	return fromResult(gen.engineContinue(label), { silent: true }).then(() => {});
}

export function enginePause(label: string): Promise<void> {
	return fromResult(gen.enginePause(label), { silent: true }).then(() => {});
}

export function engineStop(label: string): Promise<void> {
	return fromResult(gen.engineStop(label), { silent: true }).then(() => {});
}
