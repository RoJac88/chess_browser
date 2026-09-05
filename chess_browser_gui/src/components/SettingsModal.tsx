import { createMemo, createSignal, For, onMount, Show } from "solid-js";
import { useAction, useDispatch } from "../actions";
import type { Config, EngineConfig, GameViewerConfig } from "../commands";
import { getStyleCatalog } from "../commands";
import { showError } from "../notify";
import { useConfig } from "../stores/configStore";
import { applyThemeConfig, getThemeNames, isThemeMode } from "../themes";
import { isIconSize, setToolbarIconSize } from "../uiPreferences";
import { BoardStylesSection } from "./BoardStylesSection";
import { EnginesSection } from "./Engines/EnginesSection";
import {
	ChessIcon,
	DatabaseIcon,
	EngineIcon,
	PaletteIcon,
	WrenchIcon,
} from "./icons";
import { AppearanceTab } from "./SettingsModal/AppearanceTab";
import { DatabasesTab } from "./SettingsModal/DatabasesTab";
import { GameViewerTab } from "./SettingsModal/GameViewerTab";
import { DialogHeader } from "./ui/DialogHeader";
import { Modal } from "./ui/Modal";
import "./SettingsModal.css";

interface SettingsModalProps {
	onClose: () => void;
}

type SettingsTab =
	| "appearance"
	| "board"
	| "engines"
	| "gameViewer"
	| "databases";

const SETTINGS_TABS = [
	{ id: "appearance", label: "Appearance", Icon: PaletteIcon },
	{ id: "board", label: "Board & Pieces", Icon: ChessIcon },
	{ id: "databases", label: "Databases", Icon: DatabaseIcon },
	{ id: "engines", label: "Engines", Icon: EngineIcon },
	{ id: "gameViewer", label: "Game Viewer", Icon: WrenchIcon },
] as const;

export function SettingsModal(props: SettingsModalProps) {
	const dispatch = useDispatch();
	useAction({ id: "dialog.cancel", run: props.onClose });
	const configStore = useConfig();
	const [styleCatalog, setStyleCatalog] = createSignal({
		pieceSets: [] as string[],
		boardStyles: [] as string[],
	});
	const [catalogLoading, setCatalogLoading] = createSignal(true);
	const [originalTheme, setOriginalTheme] = createSignal<{
		themeMode: Config["themeMode"];
		lightTheme: string | null;
		darkTheme: string | null;
	}>({ themeMode: null, lightTheme: null, darkTheme: null });
	const [originalFontSize, setOriginalFontSize] = createSignal<number | null>(
		null,
	);
	const [originalIconSize, setOriginalIconSize] = createSignal<string | null>(
		null,
	);
	const [activeTab, setActiveTab] = createSignal<SettingsTab>("appearance");

	const loading = () => configStore.loading() || catalogLoading();

	onMount(async () => {
		try {
			const catalog = await getStyleCatalog();
			setStyleCatalog(catalog);
			const cfg = configStore.config();
			if (cfg) {
				setOriginalTheme({
					themeMode: cfg.themeMode,
					lightTheme: cfg.lightTheme,
					darkTheme: cfg.darkTheme,
				});
				setOriginalFontSize(cfg.fontSize);
				setOriginalIconSize(cfg.iconSize);
			}
		} catch {
			// catalog load failed
		} finally {
			setCatalogLoading(false);
		}
	});

	const handleThemeChange = async (
		patch: Partial<Pick<Config, "themeMode" | "lightTheme" | "darkTheme">>,
		persist = true,
	) => {
		const prev = configStore.config();
		if (!prev) return;

		const next = { ...prev, ...patch };
		applyThemeConfig(next);

		if (!persist) {
			configStore.update(() => next);
			return;
		}

		const saved = await configStore.save(patch);
		if (!saved) {
			showError("Failed to save theme", "Configuration could not be persisted");
			const rollback = { ...prev, ...originalTheme() };
			applyThemeConfig(rollback);
		}
	};

	const handleThemeModeChange = (mode: string | null) => {
		handleThemeChange({ themeMode: isThemeMode(mode) ? mode : null });
	};

	const handleLightThemeChange = (theme: string | null) => {
		handleThemeChange({
			lightTheme: theme === null || theme === "default" ? null : theme,
		});
	};

	const handleDarkThemeChange = (theme: string | null) => {
		handleThemeChange({
			darkTheme: theme === null || theme === "default" ? null : theme,
		});
	};

	const handleFontSizeChange = async (
		fontSize: number | null,
		persist = true,
	) => {
		const prev = configStore.config();
		if (!prev || fontSize == null) return;

		const next = { ...prev, fontSize };
		configStore.update(() => next);

		document.documentElement.style.setProperty(
			"--font-size-base",
			`${fontSize}rem`,
		);

		if (!persist) return;

		const saved = await configStore.save({ fontSize });
		if (!saved) {
			showError(
				"Failed to save font size",
				"Configuration could not be persisted",
			);
			if (originalFontSize() != null) {
				document.documentElement.style.setProperty(
					"--font-size-base",
					`${originalFontSize()}rem`,
				);
			}
		}
	};

	const handleIconSizeChange = async (iconSize: string | null) => {
		const prev = configStore.config();
		if (!prev || !isIconSize(iconSize)) return;

		const next = { ...prev, iconSize };
		configStore.update(() => next);
		setToolbarIconSize(iconSize);

		const saved = await configStore.save({ iconSize });
		if (!saved) {
			showError(
				"Failed to save icon size",
				"Configuration could not be persisted",
			);
			const originalSize = originalIconSize();
			if (isIconSize(originalSize)) setToolbarIconSize(originalSize);
		}
	};

	const handleResetTheme = async () => {
		await handleThemeChange(originalTheme());
	};

	const handleResetFontSize = async () => {
		await handleFontSizeChange(originalFontSize());
	};

	const handleResetIconSize = async () => {
		await handleIconSizeChange(originalIconSize());
	};

	const handleEnginesChange = async (engines: EngineConfig[]) => {
		const saved = await configStore.save({ engines });
		if (!saved) {
			showError(
				"Failed to save engines",
				"Configuration could not be persisted",
			);
		}
	};

	const handleReferenceDatabaseChange = async (path: string | null) => {
		const saved = await configStore.save({ referenceDatabase: path });
		if (!saved) {
			showError(
				"Failed to save reference database",
				"Configuration could not be persisted",
			);
		}
	};

	const saveCommonPatch = async (
		patch: Partial<Pick<Config, "maxDepth" | "writeEvalPolicy">>,
		errorTitle: string,
	) => {
		const saved = await configStore.save(patch);
		if (!saved) {
			showError(errorTitle, "Configuration could not be persisted");
		}
	};

	const handleMaxDepthChange = (depth: number | null) => {
		if (depth == null) return;
		saveCommonPatch({ maxDepth: depth }, "Failed to save max depth");
	};

	const handleWriteEvalPolicyChange = (policy: string | null) => {
		if (policy == null) return;
		saveCommonPatch(
			{ writeEvalPolicy: policy },
			"Failed to save write eval policy",
		);
	};

	const handleDisableStockfishAutodetectChange = async (value: boolean) => {
		const saved = await configStore.save({
			disableStockfishAutodetect: value,
		});
		if (!saved) {
			showError(
				"Failed to save engine discovery",
				"Configuration could not be persisted",
			);
		}
	};

	const handleGameViewerChange = async (
		patch: Partial<GameViewerConfig>,
		persist = true,
	) => {
		if (!persist) {
			const prev = configStore.config();
			if (!prev) return;
			const current = prev.gameViewer;
			configStore.update(() => ({
				...prev,
				gameViewer: { ...current, ...patch },
			}));
			return;
		}

		const config = configStore.config();
		if (!config) return;
		const saved = await configStore.save({
			gameViewer: {
				...config.gameViewer,
				...patch,
			},
		});
		if (!saved) {
			showError(
				"Failed to save game viewer settings",
				"Configuration could not be persisted",
			);
		}
	};

	const themes = createMemo(() => configStore.config()?.themes ?? null);
	function themeOptions(mode: "light" | "dark"): string[] {
		const t = themes();
		const custom = t
			? getThemeNames(t, mode).filter((name) => name !== "default")
			: [];
		return ["default", ...custom];
	}
	const lightThemeOptions = createMemo(() => themeOptions("light"));
	const darkThemeOptions = createMemo(() => themeOptions("dark"));
	const currentThemeMode = createMemo(() => {
		const m = configStore.config()?.themeMode;
		return isThemeMode(m) ? m : "system";
	});
	const currentLightTheme = createMemo(
		() => configStore.config()?.lightTheme ?? "default",
	);
	const currentDarkTheme = createMemo(
		() => configStore.config()?.darkTheme ?? "default",
	);
	const canResetTheme = createMemo(() => {
		const t = originalTheme();
		const c = configStore.config();
		if (!c) return false;
		return (
			t.themeMode !== (c.themeMode ?? null) ||
			t.lightTheme !== (c.lightTheme ?? null) ||
			t.darkTheme !== (c.darkTheme ?? null)
		);
	});
	const currentFontSize = createMemo(() => configStore.config()?.fontSize ?? 0);
	const currentIconSize = createMemo(() => {
		const s = configStore.config()?.iconSize;
		return isIconSize(s) ? s : "medium";
	});

	return (
		<Modal
			onClose={() => dispatch("dialog.cancel")}
			wide
			class="settings-modal"
			ariaLabel="Settings"
		>
			<Show when={loading()}>
				<div class="dialog__body">
					<div class="spinner" />
				</div>
			</Show>
			<Show when={!loading()}>
				<DialogHeader title="Settings" close={props.onClose} />

				<div class="settings-modal__body">
					<div
						class="settings-modal__nav"
						role="tablist"
						aria-label="Settings sections"
					>
						<For each={SETTINGS_TABS}>
							{(tab) => (
								<button
									type="button"
									role="tab"
									class="settings-modal__tab"
									classList={{
										"settings-modal__tab--active": activeTab() === tab.id,
									}}
									aria-selected={activeTab() === tab.id}
									onClick={() => setActiveTab(tab.id)}
								>
									<span class="settings-modal__tab-icon">
										<tab.Icon size={16} />
									</span>
									<span>{tab.label}</span>
								</button>
							)}
						</For>
					</div>

					<div class="settings-modal__content" role="tabpanel">
						<Show when={activeTab() === "appearance"}>
							<AppearanceTab
								lightThemeOptions={lightThemeOptions()}
								darkThemeOptions={darkThemeOptions()}
								currentThemeMode={currentThemeMode()}
								currentLightTheme={currentLightTheme()}
								currentDarkTheme={currentDarkTheme()}
								currentFontSize={currentFontSize()}
								currentIconSize={currentIconSize()}
								onThemeModeChange={handleThemeModeChange}
								onLightThemeChange={handleLightThemeChange}
								onDarkThemeChange={handleDarkThemeChange}
								onFontSizeChange={handleFontSizeChange}
								onIconSizeChange={handleIconSizeChange}
								onResetTheme={handleResetTheme}
								onResetFontSize={handleResetFontSize}
								onResetIconSize={handleResetIconSize}
								canResetTheme={canResetTheme()}
								canResetFontSize={originalFontSize() !== currentFontSize()}
								canResetIconSize={originalIconSize() !== currentIconSize()}
							/>
						</Show>
						<Show when={activeTab() === "board"}>
							<BoardStylesSection
								config={configStore.config()}
								catalog={styleCatalog()}
								onConfigChange={(next) => configStore.update(() => next)}
							/>
						</Show>
						<Show when={activeTab() === "databases"}>
							<DatabasesTab
								referenceDatabase={
									configStore.config()?.referenceDatabase ?? null
								}
								onChange={handleReferenceDatabaseChange}
							/>
						</Show>
						<Show when={activeTab() === "engines"}>
							<EnginesSection
								engines={configStore.config()?.engines ?? []}
								onEnginesChange={handleEnginesChange}
								maxDepth={configStore.config()?.maxDepth ?? 0}
								writeEvalPolicy={
									configStore.config()?.writeEvalPolicy ?? "never"
								}
								onMaxDepthChange={handleMaxDepthChange}
								onWriteEvalPolicyChange={handleWriteEvalPolicyChange}
								disableStockfishAutodetect={
									configStore.config()?.disableStockfishAutodetect ?? null
								}
								onDisableStockfishAutodetectChange={
									handleDisableStockfishAutodetectChange
								}
							/>
						</Show>
						<Show
							when={
								activeTab() === "gameViewer" && configStore.config()?.gameViewer
							}
						>
							{(cfg) => (
								<GameViewerTab
									config={cfg()}
									onChange={handleGameViewerChange}
								/>
							)}
						</Show>
					</div>
				</div>
			</Show>
		</Modal>
	);
}
