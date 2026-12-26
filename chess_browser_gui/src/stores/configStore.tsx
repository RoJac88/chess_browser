import {
	type Accessor,
	createContext,
	createSignal,
	type JSX,
	onMount,
	useContext,
} from "solid-js";
import { ActionProvider } from "../actions";
import { events } from "../bindings";
import type {
	Config,
	ConfigDiagnostic,
	ConfigLoadStatus,
	ConfigPatch,
} from "../commands";
import {
	autodetectStockfish,
	getConfigStartup,
	saveConfig,
	saveKeybindings as saveKeybindingsCommand,
} from "../commands";
import { useTauriEvent } from "../lib/composables";
import { showSuccess } from "../notify";

export interface ConfigStoreValue {
	config: Accessor<Config | null>;
	loadStatus: Accessor<ConfigLoadStatus | null>;
	diagnostics: Accessor<ConfigDiagnostic[]>;
	loading: Accessor<boolean>;
	save: (patch: ConfigPatch) => Promise<boolean>;
	/** Replaces every keybinding, keeping the comments of config.toml. */
	saveKeybindings: (keybindings: Record<string, string[]>) => Promise<boolean>;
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
	const [diagnostics, setDiagnostics] = createSignal<ConfigDiagnostic[]>([]);
	const [loading, setLoading] = createSignal(true);

	// Patches that arrive before the initial load completes: the startup
	// read may still have snapshotted the pre-patch file, so they are
	// drained right after it lands instead of being dropped.
	const pendingPatches: ConfigPatch[] = [];

	const applyPatch = (patch: ConfigPatch) => {
		setConfig((prev) => {
			if (!prev) return prev;
			const entries = Object.entries(patch) as [
				keyof Config,
				Config[keyof Config],
			][];
			const changed = entries.some(([key, value]) => prev[key] !== value);
			return changed ? { ...prev, ...patch } : prev;
		});
	};

	onMount(async () => {
		try {
			const result = await getConfigStartup();
			setConfig(result.config);
			setLoadStatus(result.status);
			setDiagnostics(result.diagnostics ?? []);
			for (const patch of pendingPatches.splice(0)) applyPatch(patch);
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

	// Saves run one after another, so the file and the echoed events end on
	// the latest table even when edits come faster than writes.
	let keybindingWrites: Promise<unknown> = Promise.resolve();
	const saveKeybindings = (
		keybindings: Record<string, string[]>,
	): Promise<boolean> => {
		const prev = config();
		if (!prev) return Promise.resolve(false);
		setConfig({ ...prev, keybindings });
		const write = keybindingWrites.then(() =>
			saveKeybindingsCommand(keybindings).then(
				() => true,
				() => {
					// Roll back only if no later edit replaced this one.
					if (config()?.keybindings === keybindings)
						setConfig((current) =>
							current ? { ...current, keybindings: prev.keybindings } : current,
						);
					return false;
				},
			),
		);
		keybindingWrites = write;
		return write;
	};

	// Live/cross-window sync: the event carries only the changed keys. The
	// saving window already holds these values, so an all-equal patch leaves
	// the store untouched — no refetch, no identity churn.
	useTauriEvent(events.configChanged, (rawPatch) => {
		// The generated wire shape is the deserialize phase (explicit nulls
		// clear tri-state fields); the store's Partial<Config> view has
		// always carried the same runtime semantics via spread.
		const patch = rawPatch as ConfigPatch;
		if (config() == null) pendingPatches.push(patch);
		else applyPatch(patch);
	});

	const update = (updater: (prev: Config) => Config) => {
		const prev = config();
		if (!prev) return;
		setConfig(updater(prev));
	};

	return {
		config,
		loadStatus,
		diagnostics,
		loading,
		save,
		saveKeybindings,
		update,
	};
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
