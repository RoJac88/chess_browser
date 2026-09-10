import { Slider as KobalteSlider } from "@kobalte/core/slider";
import { For } from "solid-js";
import "./Slider.css";

/**
 * Shared slider primitive: Kobalte's `Slider` with the app-standard track
 * (`var(--color-border)`, the same token the shared `Meter` track uses, so
 * the unfilled portion stays distinguishable from dialog backgrounds),
 * accent fill and thumb.
 *
 * Kobalte's array API is adapted to single numbers: `value` in, `onInput`
 * for live dragging and `onCommit` for drag end.
 */

export interface UiSliderProps {
	value: number;
	min: number;
	max: number;
	step?: number;
	/** Live updates while dragging. */
	onInput?: (value: number) => void;
	/** Persisted update when the drag ends. */
	onCommit?: (value: number) => void;
	ariaLabel: string;
	formatValue?: (value: number) => string;
	/** Data values rendered as threshold ticks on the track. */
	markers?: number[];
	disabled?: boolean;
	class?: string;
}

export function UiSlider(props: UiSliderProps) {
	const position = (marker: number): number => {
		const span = props.max - props.min;
		if (span <= 0) return 0;
		return Math.max(0, Math.min(100, ((marker - props.min) / span) * 100));
	};

	return (
		<KobalteSlider
			class={`ui-slider${props.class ? ` ${props.class}` : ""}`}
			minValue={props.min}
			maxValue={props.max}
			step={props.step}
			value={[props.value]}
			disabled={props.disabled}
			onChange={(values) => props.onInput?.(values[0])}
			onChangeEnd={(values) => props.onCommit?.(values[0])}
			getValueLabel={(params) =>
				(props.formatValue ?? String)(params.values[0])
			}
			aria-label={props.ariaLabel}
		>
			<KobalteSlider.Track class="ui-slider__track">
				<KobalteSlider.Fill class="ui-slider__fill" />
				<For each={props.markers ?? []}>
					{(marker) => (
						<span
							class="ui-slider__marker"
							style={{ left: `${position(marker)}%` }}
						/>
					)}
				</For>
				<KobalteSlider.Thumb class="ui-slider__thumb" />
			</KobalteSlider.Track>
		</KobalteSlider>
	);
}
