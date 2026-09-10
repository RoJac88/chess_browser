import { Meter, type MeterSegment } from "./Meter";
import "./ResultMeter.css";

/**
 * The Book tab's result-distribution meter: one rounded bar split into a
 * white / draw / black section, each labelled with its integer percentage.
 * A thin domain wrapper over the shared `Meter` (role="meter",
 * aria-valuenow reporting the white share) that only adds the three themed
 * section fills.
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

function sectionTitle(section: MeterSection): string {
	if (section.kind === "white") return `${section.pct}% white wins`;
	if (section.kind === "draw") return `${section.pct}% draws`;
	return `${section.pct}% black wins`;
}

export function ResultMeter(props: ResultMeterProps) {
	const segments = (): MeterSegment[] => {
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
		return all
			.filter((section) => section.pct > 0)
			.map((section) => ({
				percent: section.pct,
				class: `result-meter__section--${section.kind}`,
				title: sectionTitle(section),
				children:
					section.pct >= LABEL_MIN_SECTION_PCT ? `${section.pct}%` : undefined,
			}));
	};

	// Zero games: no segments, so the shared track shows bare — still
	// visible thanks to the standard track color.
	const whiteShare = () =>
		sharePercentages(props.white, props.draws, props.black)[0];

	return (
		<span class="result-meter" title={props.label}>
			<Meter
				size="lg"
				value={whiteShare()}
				minValue={0}
				maxValue={100}
				label={props.label ?? "Results"}
				getValueLabel={(params) =>
					`${props.label ?? "Results"}: ${Math.round(params.value)}% white wins`
				}
				segments={segments()}
			/>
		</span>
	);
}
