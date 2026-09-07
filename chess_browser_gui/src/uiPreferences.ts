import { createSignal } from "solid-js";
import type { Config } from "./commands";
import { applyThemeConfig } from "./themes";

export type IconSize = "small" | "medium" | "large";

const ICON_SIZES: IconSize[] = ["small", "medium", "large"];

const ICON_SIZE_SCALES: Record<IconSize, number> = {
	small: 0.8,
	medium: 1,
	large: 1.25,
};

export const DEFAULT_ICON_SIZE: IconSize = "medium";

const [iconSize, setIconSize] = createSignal<IconSize>(DEFAULT_ICON_SIZE);

export function isIconSize(
	value: string | null | undefined,
): value is IconSize {
	return value != null && (ICON_SIZES as string[]).includes(value);
}

export function toolbarIconSize(mediumPx: number): number {
	return Math.round(mediumPx * ICON_SIZE_SCALES[iconSize()]);
}

export function setToolbarIconSize(size: IconSize): void {
	setIconSize(size);
}

/** Applies the synchronous presentation layer: theme variables and color
 * scheme, base font size, toolbar icon size. Runs on every config change in
 * every window so settings saved anywhere propagate live. Board and piece
 * assets are applied separately by `applyBoardStyles` (async). */
export function applyPresentation(config: Config): void {
	applyThemeConfig(config);

	if (config.fontSize != null && config.fontSize > 0) {
		document.documentElement.style.setProperty(
			"--font-size-base",
			`${config.fontSize}rem`,
		);
	}

	setIconSize(
		isIconSize(config.iconSize) ? config.iconSize : DEFAULT_ICON_SIZE,
	);
}
