import { Meter } from "@kobalte/core/meter";
import { For, Show } from "solid-js";
import "./ResultMeter.css";

/**
 * The Book tab's result-distribution meter: one rounded bar split into a
 * white / draw / black section, each labelled with its integer percentage.
 * Built on Kobalte's `Meter` primitives (role="meter", aria-valuenow
 * reporting the white share) with three themed section fills.
 */

/** Below this width a section's label would not fit; the tooltip carries it. */
const LABEL_MIN_SECTION_PCT = 8;

export interface ResultMeterProps {
	white: number;
	draws: number;
	black: number;
	/** Accessible description, e.g. `"1. e4 results"`. */
	label?: string;
}

interface MeterSection {
	kind: "white" | "draw" | "black";
	pct: number;
}

/**
 * Rounds the three shares to integer percentages that sum to exactly 100:
 * the rounding drift (at most ±2 points) is absorbed by the largest section
 * so the bar never shows a gap or overflow.
 */
export function sharePercentages(
	white: number,
	draws: number,
	black: number,
): [number, number, number] {
	const total = white + draws + black;
	if (total <= 0) return [0, 0, 0];
	const shares = [white, draws, black].map((n) => (n / total) * 100);
	const rounded = shares.map((share) => Math.round(share));
	const drift = 100 - (rounded[0] + rounded[1] + rounded[2]);
	if (drift !== 0) {
		const largest = shares.indexOf(Math.max(...shares));
		rounded[largest] += drift;
	}
	return [rounded[0], rounded[1], rounded[2]];
}

export function ResultMeter(props: ResultMeterProps) {
	const sections = (): MeterSection[] => {
		const [white, draw, black] = sharePercentages(
			props.white,
			props.draws,
			props.black,
		);
		const all: MeterSection[] = [
			{ kind: "white", pct: white },
			{ kind: "draw", pct: draw },
			{ kind: "black", pct: black },
		];
		return all.filter((section) => section.pct > 0);
	};

	return (
		<span class="result-meter" title={props.label}>
			<Meter
				class="result-meter__root"
				value={sharePercentages(props.white, props.draws, props.black)[0]}
				minValue={0}
				maxValue={100}
				getValueLabel={(params) =>
					`${props.label ?? "Results"}: ${Math.round(params.value)}% white wins`
				}
			>
				<Meter.Track class="result-meter__track">
					<Show
						when={sections().length > 0}
						fallback={
							<span class="result-meter__section result-meter__section--empty" />
						}
					>
						<For each={sections()}>
							{(section) => (
								<span
									class={`result-meter__section result-meter__section--${section.kind}`}
									style={{ width: `${section.pct}%` }}
									title={`${section.pct}% ${section.kind === "white" ? "white wins" : section.kind === "draw" ? "draws" : "black wins"}`}
								>
									<Show when={section.pct >= LABEL_MIN_SECTION_PCT}>
										{section.pct}%
									</Show>
								</span>
							)}
						</For>
					</Show>
				</Meter.Track>
			</Meter>
		</span>
	);
}
