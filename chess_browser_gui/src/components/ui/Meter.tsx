import { Meter as KobalteMeter } from "@kobalte/core/meter";
import { Progress as KobalteProgress } from "@kobalte/core/progress";
import { For, type JSX, Show } from "solid-js";
import "./Meter.css";

/**
 * Shared bar-gauge primitive for the whole app: one track style (taken from
 * the database-properties compression bar, the meter with the clearest
 * begin/end and empty state) with two semantics.
 *
 * - `kind="meter"` renders Kobalte's `Meter` (`role="meter"`) for static
 *   gauges: result distributions, compression ratios.
 * - `kind="progress"` renders Kobalte's `Progress` (`role="progressbar"`)
 *   for ongoing operations, with optional indeterminate animation.
 *
 * The track always uses `var(--color-border)`, which contrasts against every
 * `bg-primary/secondary/surface` background in both themes, so the empty
 * portion stays distinguishable without relying on a border.
 */

export type MeterSize = "sm" | "md" | "lg";
export type MeterTone = "accent" | "success" | "info" | "warning" | "error";

export interface MeterSegment {
	/** Width as a percentage (0–100) of the track; clamped. */
	percent: number;
	/** Preset fill color; ignored when `color` is set. */
	tone?: MeterTone;
	/** Inline fill, e.g. `"var(--color-result-win-w)"`; wins over `tone`. */
	color?: string;
	/** Extra class for domain-specific fills (e.g. result colors). */
	class?: string;
	title?: string;
	children?: JSX.Element;
}

export interface MeterValueLabelParams {
	value: number;
	min: number;
	max: number;
}

export interface MeterProps {
	kind?: "meter" | "progress";
	size?: MeterSize;
	/** Fill color for single-value mode. Defaults to `"accent"`. */
	tone?: MeterTone;
	value?: number;
	minValue?: number;
	maxValue?: number;
	/** Segmented mode (e.g. white/draw/black); wins over `value`. */
	segments?: MeterSegment[];
	/** Progress-only: sliding fill for unknown totals. */
	indeterminate?: boolean;
	/** Accessible name, e.g. `"Compression 42%"`. */
	label?: string;
	getValueLabel?: (params: MeterValueLabelParams) => string;
	class?: string;
}

function clampPercent(n: number): number {
	return Math.max(0, Math.min(100, n));
}

function segmentStyle(segment: MeterSegment): JSX.CSSProperties {
	return {
		width: `${clampPercent(segment.percent)}%`,
		...(segment.color ? { background: segment.color } : {}),
	};
}

export function Meter(props: MeterProps) {
	const kind = () => props.kind ?? "meter";
	const size = () => props.size ?? "md";
	const tone = () => props.tone ?? "accent";
	const min = () => props.minValue ?? 0;
	const max = () => props.maxValue ?? 100;
	const indeterminate = () =>
		(props.indeterminate ?? false) && kind() === "progress";

	const singlePercent = () => {
		const span = max() - min();
		if (span <= 0) return 0;
		return clampPercent((((props.value ?? min()) - min()) / span) * 100);
	};

	const visibleSegments = () =>
		(props.segments ?? []).filter((segment) => segment.percent > 0);

	const rootClass = () =>
		`ui-meter ui-meter--${size()}${props.class ? ` ${props.class}` : ""}`;

	const content = (): JSX.Element => (
		<Show
			when={indeterminate()}
			fallback={
				<Show
					when={props.segments != null}
					fallback={
						<span
							class={`ui-meter__fill ui-meter__fill--${tone()} ui-meter__fill--determinate`}
							style={{ width: `${singlePercent()}%` }}
						/>
					}
				>
					<For each={visibleSegments()}>
						{(segment) => (
							<span
								class={`ui-meter__segment${segment.tone ? ` ui-meter__fill--${segment.tone}` : ""}${segment.class ? ` ${segment.class}` : ""}`}
								style={segmentStyle(segment)}
								title={segment.title}
							>
								{segment.children}
							</span>
						)}
					</For>
				</Show>
			}
		>
			<span
				class={`ui-meter__fill ui-meter__fill--${tone()} ui-meter__fill--indeterminate`}
			/>
		</Show>
	);

	return (
		<Show
			when={kind() === "progress"}
			fallback={
				<KobalteMeter
					class={rootClass()}
					value={props.value ?? min()}
					minValue={min()}
					maxValue={max()}
					aria-label={props.label}
					getValueLabel={props.getValueLabel}
				>
					<KobalteMeter.Track class="ui-meter__track">
						{content()}
					</KobalteMeter.Track>
				</KobalteMeter>
			}
		>
			<KobalteProgress
				class={rootClass()}
				value={props.value ?? min()}
				minValue={min()}
				maxValue={max()}
				indeterminate={indeterminate()}
				aria-label={props.label}
				getValueLabel={props.getValueLabel}
			>
				<KobalteProgress.Track class="ui-meter__track">
					{content()}
				</KobalteProgress.Track>
			</KobalteProgress>
		</Show>
	);
}
