import type { ConfigPatch_Deserialize, StyleCatalog } from "../bindings";
import { commands as gen } from "../bindings";
import { fromRaw, fromResult } from "./error";
import type { ConfigLoadResult, ConfigPatch } from "./types";

export function getConfigStartup(): Promise<ConfigLoadResult> {
	// The Serialize variant is the complete on-disk config; the cast only
	// reconciles the TS view (required backend keys vs the frontend model).
	return fromRaw(gen.getConfigStartup()).then((r) => r as ConfigLoadResult);
}

export function getConfigDirectory(): Promise<string> {
	return fromRaw(gen.getConfigDirectory());
}

export function resolveConfigAsset(path: string): Promise<string> {
	return fromResult(gen.resolveConfigAsset(path), { silent: true });
}

export function getStyleCatalog(): Promise<StyleCatalog> {
	return fromRaw(gen.getStyleCatalog());
}

export function saveConfig(patch: ConfigPatch): Promise<void> {
	return fromResult(gen.saveConfig(patch as ConfigPatch_Deserialize), {
		silent: true,
	}).then(() => {});
}

/** The built-in keybindings (the loaded config has them merged in). */
export function getDefaultKeybindings(): Promise<Record<string, string[]>> {
	return fromRaw(gen.getDefaultKeybindings());
}

/** Writes the whole `[keybindings]` table, keeping the file's comments. */
export function saveKeybindings(
	keybindings: Record<string, string[]>,
): Promise<void> {
	return fromResult(gen.saveKeybindings(keybindings), { silent: true }).then(
		() => {},
	);
}
