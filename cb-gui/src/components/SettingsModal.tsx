import { createMemo, createSignal, For, onMount, Show } from "solid-js";
import type { Config, EngineConfig, GameViewerConfig } from "../commands";
import { getStyleCatalog } from "../commands";
import { showError } from "../notify";
import { applyThemeConfig, getThemeNames, isThemeMode } from "../themes";
import { isIconSize, setToolbarIconSize } from "../uiPreferences";
import { capitalize } from "../utils";
import { useConfig } from "../stores/configStore";
import { EnginesSection } from "./Engines/EnginesSection";
import { BoardStylesSection } from "./BoardStylesSection";
import { ChessIcon, EngineIcon, PaletteIcon, WrenchIcon } from "./icons";
import { CheckboxRow } from "./ui/CheckboxRow";
import { DialogHeader } from "./ui/DialogHeader";
import { Field } from "./ui/Field";
import { Modal } from "./ui/Modal";
import { NumberInput } from "./ui/NumberInput";
import { Slider } from "@kobalte/core/slider";
import "./ui/Slider.css";
import { SelectField } from "./ui/SelectField";
import { Section } from "./ui/Section";
import { Button } from "./ui/Button";
import "./SettingsModal.css";

interface SettingsModalProps {
	onClose: () => void;
}

const DEFAULT_FONT_SIZE = 0.95;
const DEFAULT_ICON_SIZE = "medium";

type SettingsTab = "appearance" | "board" | "engines" | "gameViewer";

const SETTINGS_TABS = [
	{ id: "appearance", label: "Appearance", Icon: PaletteIcon },
	{ id: "board", label: "Board & Pieces", Icon: ChessIcon },
	{ id: "engines", label: "Engines", Icon: EngineIcon },
	{ id: "gameViewer", label: "Game Viewer", Icon: WrenchIcon },
] as const;

export function SettingsModal(props: SettingsModalProps) {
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
				setOriginalFontSize(cfg.fontSize ?? DEFAULT_FONT_SIZE);
				setOriginalIconSize(
					isIconSize(cfg.iconSize) ? cfg.iconSize : DEFAULT_ICON_SIZE,
				);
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

	const handleFontSizeChange = async (fontSize: number | null, persist = true) => {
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
			showError("Failed to save font size", "Configuration could not be persisted");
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
			showError("Failed to save icon size", "Configuration could not be persisted");
			const originalSize = originalIconSize();
			const original = isIconSize(originalSize)
				? originalSize
				: DEFAULT_ICON_SIZE;
			setToolbarIconSize(original);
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
		const saved = await configStore.save({ engines });
		if (!saved) {
			showError("Failed to save engines", "Configuration could not be persisted");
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
		saveCommonPatch({ maxDepth: depth }, "Failed to save max depth");
	};

	const handleWriteEvalPolicyChange = (policy: string | null) => {
		saveCommonPatch(
			{ writeEvalPolicy: policy },
			"Failed to save write eval policy",
		);
	};

	const handleGameViewerChange = async (patch: Partial<GameViewerConfig>, persist = true) => {
		if (!persist) {
			const prev = configStore.config();
			if (!prev) return;
			const current: GameViewerConfig = prev.gameViewer ?? {
				mouseWheel: "mainline",
				boardOrientation: "last_used",
				clockPane: "when_available",
				enginePane: "always",
				showNavigationButtons: false,
				autoplayIntervalMs: 3000,
			};
			configStore.update(() => ({ ...prev, gameViewer: { ...current, ...patch } }));
			return;
		}

		const saved = await configStore.save({
			gameViewer: {
				...(configStore.config()?.gameViewer ?? {
					mouseWheel: "mainline",
					boardOrientation: "last_used",
					clockPane: "when_available",
					enginePane: "always",
					showNavigationButtons: false,
					autoplayIntervalMs: 3000,
				}),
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
	const themeOptions = createMemo(() => {
		const t = themes();
		const custom = t
			? getThemeNames(t).filter((name) => name !== "default")
			: [];
		return ["default", ...custom];
	});
	const currentThemeMode = createMemo(() => {
		const m = configStore.config()?.themeMode;
		return isThemeMode(m) ? m : "system";
	});
	const currentLightTheme = createMemo(() => configStore.config()?.lightTheme ?? "default");
	const currentDarkTheme = createMemo(() => configStore.config()?.darkTheme ?? "default");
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
	const currentFontSize = createMemo(
		() => configStore.config()?.fontSize ?? DEFAULT_FONT_SIZE,
	);
	const currentIconSize = createMemo(() => {
		const s = configStore.config()?.iconSize;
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
						<Show when={activeTab() === "board"}>
							<BoardStylesSection
								config={configStore.config()}
								catalog={styleCatalog()}
								onConfigChange={(next) => configStore.update(() => next)}
							/>
						</Show>
						<Show when={activeTab() === "engines"}>
							<EnginesSection
								engines={configStore.config()?.engines ?? []}
								onEnginesChange={handleEnginesChange}
								maxDepth={configStore.config()?.maxDepth ?? null}
								writeEvalPolicy={configStore.config()?.writeEvalPolicy ?? null}
								onMaxDepthChange={handleMaxDepthChange}
								onWriteEvalPolicyChange={handleWriteEvalPolicyChange}
							/>
						</Show>
						<Show when={activeTab() === "gameViewer"}>
							<GameViewerTab
								config={
									configStore.config()?.gameViewer ?? {
										mouseWheel: "mainline",
										boardOrientation: "last_used",
										clockPane: "when_available",
										enginePane: "always",
										showNavigationButtons: false,
										autoplayIntervalMs: 3000,
									}
								}
								onChange={handleGameViewerChange}
							/>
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
			<Section
				title="Theme"
				description="Choose whether to follow the system color scheme and which themes to use in light and dark mode. Changes apply immediately."
			>

				<Field
					label="Theme Mode"
					action={props.canResetTheme && (
						<Button class="field__action-button" onClick={props.onResetTheme}>
							Reset
						</Button>
					)}
				>
						<SelectField
							options={themeModeOptions}
							optionValue={(opt: string) => opt}
							optionLabel={(opt: string) => capitalize(opt)}
							placeholder="Select theme mode"
							value={props.currentThemeMode}
							onChange={props.onThemeModeChange}
							ariaLabel="Select theme mode"
						/>
				</Field>

				<Field label="Light Theme">
						<SelectField
							options={props.themeOptions}
							optionValue={(opt: string) => opt}
							optionLabel={(opt: string) => capitalize(opt)}
							placeholder="Select light theme"
							value={props.currentLightTheme}
							onChange={props.onLightThemeChange}
							ariaLabel="Select light theme"
						/>
				</Field>

				<Field label="Dark Theme">
						<SelectField
							options={props.themeOptions}
							optionValue={(opt: string) => opt}
							optionLabel={(opt: string) => capitalize(opt)}
							placeholder="Select dark theme"
							value={props.currentDarkTheme}
							onChange={props.onDarkThemeChange}
							ariaLabel="Select dark theme"
						/>
				</Field>
			</Section>

			<Section title="Font Size" description="Base font size for the application.">
				<Field
					label="Font Size"
					action={props.canResetFontSize && (
						<Button class="field__action-button" onClick={props.onResetFontSize}>
							Reset
						</Button>
					)}
				>
						<SelectField
							options={fontSizeOptions}
							optionValue={(opt: number) => opt}
							optionLabel={(opt: number) => `${Math.round(opt * 100)}%`}
							placeholder="Select font size"
							value={props.currentFontSize}
							onChange={props.onFontSizeChange}
							ariaLabel="Select font size"
						/>
				</Field>
			</Section>

			<Section
				title="Toolbar Icons"
				description="Size of the icons in toolbars across the application."
			>
				<Field
					label="Icon Size"
					action={props.canResetIconSize && (
						<Button class="field__action-button" onClick={props.onResetIconSize}>
							Reset
						</Button>
					)}
				>
						<SelectField
							options={iconSizeOptions}
							optionValue={(opt: string) => opt}
							optionLabel={(opt: string) => capitalize(opt)}
							placeholder="Select icon size"
							value={props.currentIconSize}
							onChange={props.onIconSizeChange}
							ariaLabel="Select icon size"
						/>
				</Field>
			</Section>
		</div>
	);
}

function GameViewerTab(props: {
	config: GameViewerConfig;
	onChange: (patch: Partial<GameViewerConfig>, persist?: boolean) => void;
}) {
	const mouseWheelOptions: GameViewerConfig["mouseWheel"][] = [
		"mainline",
		"prompt",
		"none",
	];
	const boardOrientationOptions: GameViewerConfig["boardOrientation"][] = [
		"white",
		"black",
		"last_used",
	];
	const paneOptions: GameViewerConfig["clockPane"][] = [
		"always",
		"when_available",
		"never",
	];

	return (
		<div>
			<Section
				title="Navigation"
				description="Control how the board navigates through moves."
			>
				<Field label="Mouse wheel">
					<SelectField
						options={mouseWheelOptions}
						optionValue={(opt) => opt}
						optionLabel={(opt) =>
							opt === "mainline"
								? "Mainline"
								: opt === "prompt"
									? "Prompt"
									: "None"
						}
						placeholder="Select behavior"
						value={props.config.mouseWheel}
						onChange={(v) => v && props.onChange({ mouseWheel: v })}
						ariaLabel="Select mouse wheel behavior"
					/>
				</Field>

				<Field label="Board orientation">
					<SelectField
						options={boardOrientationOptions}
						optionValue={(opt) => opt}
						optionLabel={(opt) =>
							opt === "white"
								? "White"
								: opt === "black"
									? "Black"
									: "Last Used"
						}
						placeholder="Select orientation"
						value={props.config.boardOrientation}
						onChange={(v) => v && props.onChange({ boardOrientation: v })}
						ariaLabel="Select board orientation"
					/>
				</Field>

				<Field label="Navigation buttons">
					<CheckboxRow
						checked={props.config.showNavigationButtons}
						onChange={(v) => props.onChange({ showNavigationButtons: v })}
						label="Show navigation buttons below the board"
					/>
				</Field>
			</Section>

			<Section title="Panels" description="Control when side panels are displayed.">
				<Field label="Clock pane">
					<SelectField
						options={paneOptions}
						optionValue={(opt) => opt}
						optionLabel={(opt) =>
							opt === "always"
								? "Always"
								: opt === "when_available"
									? "When Available"
									: "Never"
						}
						placeholder="Select visibility"
						value={props.config.clockPane}
						onChange={(v) => v && props.onChange({ clockPane: v })}
						ariaLabel="Select clock pane visibility"
					/>
				</Field>

				<Field label="Engine pane">
					<SelectField
						options={paneOptions}
						optionValue={(opt) => opt}
						optionLabel={(opt) =>
							opt === "always"
								? "Always"
								: opt === "when_available"
									? "When Available"
									: "Never"
						}
						placeholder="Select visibility"
						value={props.config.enginePane}
						onChange={(v) => v && props.onChange({ enginePane: v })}
						ariaLabel="Select engine pane visibility"
					/>
				</Field>
			</Section>

			<Section
				title="Autoplay"
				description="Interval between moves when using the play button."
			>
				<Field label="Interval (ms)">
					<div class="ui-slider-row">
						<NumberInput
							defaultValue={String(props.config.autoplayIntervalMs)}
							value={String(props.config.autoplayIntervalMs)}
							min={10}
							max={1000}
							step={10}
							ariaLabel="Autoplay interval in milliseconds"
							size="numeric"
							onInput={(v) => {
								const n = Number(v);
								if (!Number.isNaN(n)) {
									props.onChange({ autoplayIntervalMs: n }, false);
								}
							}}
							onBlur={(v) => {
								const n = Number(v);
								if (!Number.isNaN(n)) {
									props.onChange({ autoplayIntervalMs: n });
								}
							}}
						/>
						<Slider
							class="ui-slider"
							minValue={10}
							maxValue={1000}
							step={10}
							value={[props.config.autoplayIntervalMs]}
							onChange={(v) => props.onChange({ autoplayIntervalMs: v[0] }, false)}
							onChangeEnd={(v) => props.onChange({ autoplayIntervalMs: v[0] })}
							getValueLabel={(params) => `${params.values[0]}ms`}
						>
							<Slider.Track class="ui-slider__track">
								<Slider.Fill class="ui-slider__fill" />
								<Slider.Thumb class="ui-slider__thumb" />
							</Slider.Track>
						</Slider>
					</div>
				</Field>
			</Section>
		</div>
	);
}
