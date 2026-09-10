import { Meter } from "./Meter";

/**
 * Task progress bar: a thin wrapper over the shared `Meter` with
 * `role="progressbar"` semantics (correct for ongoing operations, as opposed
 * to `role="meter"` for static gauges). `value == null` renders the
 * indeterminate slide for unknown totals. Track and fill styling come from
 * `Meter.css`.
 */

interface ProgressBarProps {
	value?: number;
	label?: string;
}

export function ProgressBar(props: ProgressBarProps) {
	return (
		<Meter
			kind="progress"
			size="md"
			tone="accent"
			value={props.value ?? 0}
			minValue={0}
			maxValue={100}
			indeterminate={props.value == null}
			label={props.label}
		/>
	);
}
