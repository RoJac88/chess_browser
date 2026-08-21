import type { Config, ThemeMode } from "./types";

export type { ThemeMode } from "./types";
export type ThemeScheme = "light" | "dark";

const THEME_MODES: ThemeMode[] = ["light", "dark", "system"];
// Themes without an explicit _light or _dark suffix are dark themes.
const DEFAULT_THEME_SCHEME: ThemeScheme = "dark";

export function isThemeMode(value: unknown): value is ThemeMode {
	return typeof value === "string" && (THEME_MODES as string[]).includes(value);
}

// snake_case to kebab-case
export function toKebabCase(str: string): string {
	return str.replace(/_/g, "-");
}

// Apply custom theme CSS variables to :root
let appliedThemeVars: string[] = [];
let systemMediaQuery: MediaQueryList | null = null;
let latestConfig: Config | null = null;

function applyThemeVars(
	themeName: string,
	themes: Record<string, Record<string, string>>,
): void {
	const theme = themes[themeName];
	if (!theme) return;

	const root = document.documentElement;
	appliedThemeVars = [];
	for (const [key, value] of Object.entries(theme)) {
		const cssVar = `--${toKebabCase(key)}`;
		root.style.setProperty(cssVar, value);
		appliedThemeVars.push(cssVar);
	}
}

// Revert any applied custom theme overrides, falling back to the built-in themes.css values
function clearThemeVars(): void {
	const root = document.documentElement;
	for (const cssVar of appliedThemeVars) {
		root.style.removeProperty(cssVar);
	}
	appliedThemeVars = [];
}

export function resolveScheme(mode: ThemeMode): ThemeScheme {
	if (mode === "system") {
		return window.matchMedia("(prefers-color-scheme: dark)").matches
			? "dark"
			: "light";
	}
	return mode;
}

export function effectiveThemeName(config: Config): string | null {
	const scheme = resolveScheme(config.themeMode ?? "system");
	const name = scheme === "light" ? config.lightTheme : config.darkTheme;
	return name == null || name === "default" ? null : name;
}

function handleSystemSchemeChange(): void {
	if (latestConfig) {
		applyThemeConfig(latestConfig);
	}
}

function registerSystemThemeListener(): void {
	if (systemMediaQuery) {
		systemMediaQuery.removeEventListener("change", handleSystemSchemeChange);
	}
	systemMediaQuery = window.matchMedia("(prefers-color-scheme: dark)");
	systemMediaQuery.addEventListener("change", handleSystemSchemeChange);
}

export function applyThemeConfig(config: Config): void {
	latestConfig = config;

	const scheme = resolveScheme(config.themeMode ?? "system");
	document.documentElement.dataset.theme = scheme;

	const name = effectiveThemeName(config);
	if (name && config.themes?.[name]) {
		applyThemeVars(name, config.themes);
	} else {
		clearThemeVars();
	}

	if (config.themeMode === "system") {
		registerSystemThemeListener();
	} else if (systemMediaQuery) {
		systemMediaQuery.removeEventListener("change", handleSystemSchemeChange);
		systemMediaQuery = null;
	}
}

export function getThemeNames(
	themes: Record<string, Record<string, string>> | null,
	scheme: ThemeScheme,
): string[] {
	if (!themes) return [];

	return Object.keys(themes).filter((name) => {
		if (name.endsWith("_light")) return scheme === "light";
		if (name.endsWith("_dark")) return scheme === "dark";
		return scheme === DEFAULT_THEME_SCHEME;
	});
}

export function formatThemeName(name: string): string {
	return name
		.replace(/_(light|dark)$/, "")
		.replace(/_/g, " ")
		.replace(/^./, (char) => char.toUpperCase());
}
