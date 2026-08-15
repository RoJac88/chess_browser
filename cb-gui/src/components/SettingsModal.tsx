import { Button } from "@kobalte/core/button";
import { CloseButton } from "@kobalte/core/dialog";
import { createMemo, createSignal, For, onMount, Show } from "solid-js";
import type { Config, EngineConfig } from "../commands";
import { getConfig, saveConfig } from "../commands";
import { showError } from "../notify";
import { applyThemeConfig, getThemeNames, isThemeMode } from "../themes";
import { isIconSize, setToolbarIconSize } from "../uiPreferences";
import { capitalize } from "../utils";
import { EnginesSection } from "./Engines/EnginesSection";
import { CloseIcon, EngineIcon, PaletteIcon, WrenchIcon } from "./icons";
import { Modal } from "./ui/Modal";
import { SelectField } from "./ui/SelectField";
import "./SettingsModal.css";

interface SettingsModalProps {
	onClose: () => void;
}

const DEFAULT_FONT_SIZE = 0.95;
const DEFAULT_ICON_SIZE = "medium";

type SettingsTab = "appearance" | "engines" | "advanced";

const SETTINGS_TABS = [
	{ id: "appearance", label: "Appearance", Icon: PaletteIcon },
	{ id: "engines", label: "Engines", Icon: EngineIcon },
	{ id: "advanced", label: "Advanced", Icon: WrenchIcon },
] as const;

export function SettingsModal(props: SettingsModalProps) {
	const [config, setConfig] = createSignal<Config | null>(null);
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
	const [loading, setLoading] = createSignal(true);
	const [activeTab, setActiveTab] = createSignal<SettingsTab>("appearance");

	onMount(async () => {
		try {
			const cfg = await getConfig();
			setConfig(cfg);
			setOriginalTheme({
				themeMode: cfg.themeMode,
				lightTheme: cfg.lightTheme,
				darkTheme: cfg.darkTheme,
			});
			setOriginalFontSize(cfg.fontSize ?? DEFAULT_FONT_SIZE);
			setOriginalIconSize(
				isIconSize(cfg.iconSize) ? cfg.iconSize : DEFAULT_ICON_SIZE,
			);
		} catch {
			setConfig(null);
		} finally {
			setLoading(false);
		}
	});

	const handleThemeChange = async (
		patch: Partial<Pick<Config, "themeMode" | "lightTheme" | "darkTheme">>,
	) => {
		if (!config()) return;

		const newConfig = { ...config()!, ...patch };
		setConfig(newConfig);
		applyThemeConfig(newConfig);

		try {
			await saveConfig(newConfig);
		} catch (err) {
			showError(
				"Failed to save theme",
				err instanceof Error ? err.message : String(err),
			);
			const rollback = { ...config()!, ...originalTheme() };
			setConfig(rollback);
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

	const handleFontSizeChange = async (fontSize: number | null) => {
		if (!config() || fontSize == null) return;

		const newConfig = { ...config()!, fontSize };
		setConfig(newConfig);

		document.documentElement.style.setProperty(
			"--font-size-base",
			`${fontSize}rem`,
		);

		try {
			await saveConfig(newConfig);
		} catch (err) {
			showError(
				"Failed to save font size",
				err instanceof Error ? err.message : String(err),
			);
			if (originalFontSize() != null) {
				document.documentElement.style.setProperty(
					"--font-size-base",
					`${originalFontSize()}rem`,
				);
			}
			setConfig(config());
		}
	};

	const handleIconSizeChange = async (iconSize: string | null) => {
		if (!config() || !isIconSize(iconSize)) return;

		const newConfig = { ...config()!, iconSize };
		setConfig(newConfig);
		setToolbarIconSize(iconSize);

		try {
			await saveConfig(newConfig);
		} catch (err) {
			showError(
				"Failed to save icon size",
				err instanceof Error ? err.message : String(err),
			);
			const originalSize = originalIconSize();
			const original = isIconSize(originalSize)
				? originalSize
				: DEFAULT_ICON_SIZE;
			setToolbarIconSize(original);
			setConfig(config());
		}
	};

	const handleResetTheme = async () => {
		await handleThemeChange(originalTheme());
	};

	const handleResetFontSize = async () => {
		await handleFontSizeChange(originalFontSize() ?? DEFAULT_FONT_SIZE);
	};

	const handleResetIconSize = async () => {
		await handleIconSizeChange(originalIconSize() ?? DEFAULT_ICON_SIZE);
	};

	const handleEnginesChange = async (engines: EngineConfig[]) => {
		const previous = config();
		if (!previous) return;

		const newConfig = { ...previous, engines };
		setConfig(newConfig);

		try {
			await saveConfig(newConfig);
		} catch (err) {
			showError(
				"Failed to save engines",
				err instanceof Error ? err.message : String(err),
			);
			setConfig(previous);
		}
	};

	const saveCommonPatch = async (
		patch: Partial<Pick<Config, "maxDepth" | "writeEvalPolicy">>,
		errorTitle: string,
	) => {
		const previous = config();
		if (!previous) return;

		const newConfig = { ...previous, ...patch };
		setConfig(newConfig);

		try {
			await saveConfig(newConfig);
		} catch (err) {
			showError(errorTitle, err instanceof Error ? err.message : String(err));
			setConfig(previous);
		}
	};

	const handleMaxDepthChange = (depth: number | null) => {
		saveCommonPatch({ maxDepth: depth }, "Failed to save max depth");
	};

	const handleWriteEvalPolicyChange = (policy: string | null) => {
		saveCommonPatch(
			{ writeEvalPolicy: policy },
			"Failed to save write eval policy",
		);
	};

	const themes = createMemo(() => config()?.themes ?? null);
	const themeOptions = createMemo(() => {
		const t = themes();
		const custom = t
			? getThemeNames(t).filter((name) => name !== "default")
			: [];
		return ["default", ...custom];
	});
	const currentThemeMode = createMemo(() => {
		const m = config()?.themeMode;
		return isThemeMode(m) ? m : "system";
	});
	const currentLightTheme = createMemo(() => config()?.lightTheme ?? "default");
	const currentDarkTheme = createMemo(() => config()?.darkTheme ?? "default");
	const canResetTheme = createMemo(() => {
		const t = originalTheme();
		const c = config();
		if (!c) return false;
		return (
			t.themeMode !== (c.themeMode ?? null) ||
			t.lightTheme !== (c.lightTheme ?? null) ||
			t.darkTheme !== (c.darkTheme ?? null)
		);
	});
	const currentFontSize = createMemo(
		() => config()?.fontSize ?? DEFAULT_FONT_SIZE,
	);
	const currentIconSize = createMemo(() => {
		const s = config()?.iconSize;
		return isIconSize(s) ? s : DEFAULT_ICON_SIZE;
	});

	return (
		<Modal
			onClose={props.onClose}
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
				<div class="settings-modal__header">
					<h2 class="dialog__title">Settings</h2>
					<CloseButton
						class="settings-modal__close"
						type="button"
						title="Close"
					>
						<CloseIcon size={14} />
					</CloseButton>
				</div>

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
								themeOptions={themeOptions()}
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
						<Show when={activeTab() === "engines"}>
							<EnginesSection
								engines={config()?.engines ?? []}
								onEnginesChange={handleEnginesChange}
								maxDepth={config()?.maxDepth ?? null}
								writeEvalPolicy={config()?.writeEvalPolicy ?? null}
								onMaxDepthChange={handleMaxDepthChange}
								onWriteEvalPolicyChange={handleWriteEvalPolicyChange}
							/>
						</Show>
						<Show when={activeTab() === "advanced"}>
							<div class="settings-modal__placeholder">
								<p>Advanced settings are not available yet.</p>
							</div>
						</Show>
					</div>
				</div>
			</Show>
		</Modal>
	);
}

function AppearanceTab(props: {
	themeOptions: string[];
	currentThemeMode: string;
	currentLightTheme: string;
	currentDarkTheme: string;
	currentFontSize: number | null;
	currentIconSize: string | null;
	onThemeModeChange: (mode: string | null) => void;
	onLightThemeChange: (theme: string | null) => void;
	onDarkThemeChange: (theme: string | null) => void;
	onFontSizeChange: (size: number | null) => void;
	onIconSizeChange: (size: string | null) => void;
	onResetTheme: () => void;
	onResetFontSize: () => void;
	onResetIconSize: () => void;
	canResetTheme: boolean;
	canResetFontSize: boolean;
	canResetIconSize: boolean;
}) {
	const themeModeOptions = ["light", "dark", "system"];
	const fontSizeOptions = [0.75, 0.8, 0.85, 0.9, 0.95, 1.0, 1.05, 1.1, 1.15, 1.2];
	const iconSizeOptions = ["small", "medium", "large"];

	return (
		<div>
			<div class="settings-modal__section">
				<h3 class="settings-modal__section-title">Theme</h3>
				<p class="settings-modal__section-description">
					Choose whether to follow the system color scheme and which themes to
					use in light and dark mode. Changes apply immediately.
				</p>

				<div class="settings-modal__field">
					<label class="settings-modal__label">Theme Mode</label>
					<div class="settings-modal__field-row">
						<SelectField
							options={themeModeOptions}
							optionValue={(opt: string) => opt}
							optionLabel={(opt: string) => capitalize(opt)}
							placeholder="Select theme mode"
							value={props.currentThemeMode}
							onChange={props.onThemeModeChange}
							ariaLabel="Select theme mode"
						/>
						{props.canResetTheme && (
							<Button
								class="settings-modal__reset-button"
								onClick={props.onResetTheme}
							>
								Reset
							</Button>
						)}
					</div>
				</div>

				<div class="settings-modal__field">
					<label class="settings-modal__label">Light Theme</label>
					<div class="settings-modal__field-row">
						<SelectField
							options={props.themeOptions}
							optionValue={(opt: string) => opt}
							optionLabel={(opt: string) => capitalize(opt)}
							placeholder="Select light theme"
							value={props.currentLightTheme}
							onChange={props.onLightThemeChange}
							ariaLabel="Select light theme"
						/>
					</div>
				</div>

				<div class="settings-modal__field">
					<label class="settings-modal__label">Dark Theme</label>
					<div class="settings-modal__field-row">
						<SelectField
							options={props.themeOptions}
							optionValue={(opt: string) => opt}
							optionLabel={(opt: string) => capitalize(opt)}
							placeholder="Select dark theme"
							value={props.currentDarkTheme}
							onChange={props.onDarkThemeChange}
							ariaLabel="Select dark theme"
						/>
					</div>
				</div>
			</div>

			<div class="settings-modal__section">
				<h3 class="settings-modal__section-title">Font Size</h3>
				<p class="settings-modal__section-description">
					Base font size for the application.
				</p>
				<div class="settings-modal__field">
					<label class="settings-modal__label">Font Size</label>
					<div class="settings-modal__field-row">
						<SelectField
							options={fontSizeOptions}
							optionValue={(opt: number) => opt}
							optionLabel={(opt: number) => `${Math.round(opt * 100)}%`}
							placeholder="Select font size"
							value={props.currentFontSize}
							onChange={props.onFontSizeChange}
							ariaLabel="Select font size"
						/>
						{props.canResetFontSize && (
							<Button
								class="settings-modal__reset-button"
								onClick={props.onResetFontSize}
							>
								Reset
							</Button>
						)}
					</div>
				</div>
			</div>

			<div class="settings-modal__section">
				<h3 class="settings-modal__section-title">Toolbar Icons</h3>
				<p class="settings-modal__section-description">
					Size of the icons in toolbars across the application.
				</p>
				<div class="settings-modal__field">
					<label class="settings-modal__label">Icon Size</label>
					<div class="settings-modal__field-row">
						<SelectField
							options={iconSizeOptions}
							optionValue={(opt: string) => opt}
							optionLabel={(opt: string) => capitalize(opt)}
							placeholder="Select icon size"
							value={props.currentIconSize}
							onChange={props.onIconSizeChange}
							ariaLabel="Select icon size"
						/>
						{props.canResetIconSize && (
							<Button
								class="settings-modal__reset-button"
								onClick={props.onResetIconSize}
							>
								Reset
							</Button>
						)}
					</div>
				</div>
			</div>
		</div>
	);
}
