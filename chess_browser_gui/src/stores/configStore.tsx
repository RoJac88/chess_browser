import {
	type Accessor,
	createContext,
	createSignal,
	type JSX,
	onMount,
	useContext,
} from "solid-js";
import { ActionProvider } from "../actions";
import { autodetectStockfish, getConfigStartup, saveConfig } from "../commands";
import type { Config, ConfigLoadStatus, ConfigPatch } from "../dto";
import { useTauriEvent } from "../lib/composables";
import { showSuccess } from "../notify";

export interface ConfigStoreValue {
	config: Accessor<Config | null>;
	loadStatus: Accessor<ConfigLoadStatus | null>;
	loading: Accessor<boolean>;
	save: (patch: ConfigPatch) => Promise<boolean>;
	update: (updater: (prev: Config) => Config) => void;
}

const ConfigContext = createContext<ConfigStoreValue>();

export function useConfig(): ConfigStoreValue {
	const ctx = useContext(ConfigContext);
	if (!ctx) throw new Error("useConfig must be used within a ConfigProvider");
	return ctx;
}

export function createConfigStore(): ConfigStoreValue {
	const [config, setConfig] = createSignal<Config | null>(null);
	const [loadStatus, setLoadStatus] = createSignal<ConfigLoadStatus | null>(
		null,
	);
	const [loading, setLoading] = createSignal(true);

	onMount(async () => {
		try {
			const result = await getConfigStartup();
			setConfig(result.config);
			setLoadStatus(result.status);
			const empty = !result.config.engines?.length;
			const optedOut = !!result.config.disableStockfishAutodetect;
			if (empty && !optedOut) {
				// Totally non-blocking: don't await, don't delay loading=false.
				void autodetectStockfish()
					.then((added) => {
						if (added) {
							showSuccess(
								"Stockfish detected",
								`Automatically added ${added.name} from ${added.path}`,
							);
						}
					})
					.catch(() => {});
			}
		} catch {
			// use defaults
		} finally {
			setLoading(false);
		}
	});

	const save = async (patch: ConfigPatch): Promise<boolean> => {
		const prev = config();
		if (!prev) return false;
		const next = { ...prev, ...patch };
		setConfig(next);
		try {
			await saveConfig(patch);
			return true;
		} catch {
			setConfig(prev);
			return false;
		}
	};

	// Live/cross-window sync: the event carries only the changed keys. The
	// saving window already holds these values, so an all-equal patch leaves
	// the store untouched — no refetch, no identity churn.
	useTauriEvent<ConfigPatch>("config-changed", (patch) => {
		setConfig((prev) => {
			if (!prev) return prev;
			const entries = Object.entries(patch) as [
				keyof Config,
				Config[keyof Config],
			][];
			const changed = entries.some(([key, value]) => prev[key] !== value);
			return changed ? { ...prev, ...patch } : prev;
		});
	});

	const update = (updater: (prev: Config) => Config) => {
		const prev = config();
		if (!prev) return;
		setConfig(updater(prev));
	};

	return { config, loadStatus, loading, save, update };
}

export function ConfigProvider(props: {
	store: ConfigStoreValue;
	children: JSX.Element;
}) {
	return (
		<ConfigContext.Provider value={props.store}>
			<ActionProvider keybindings={() => props.store.config()?.keybindings}>
				{props.children}
			</ActionProvider>
		</ConfigContext.Provider>
	);
}
