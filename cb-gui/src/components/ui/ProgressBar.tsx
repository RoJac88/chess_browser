import { Show } from "solid-js";
import "./ProgressBar.css";

interface ProgressBarProps {
	value?: number;
	label?: string;
}

export function ProgressBar(props: ProgressBarProps) {
	const percentage = () => Math.max(0, Math.min(100, props.value ?? 0));
	return (
		<div
			class="progress-bar"
			role="progressbar"
			aria-label={props.label}
			aria-valuemin="0"
			aria-valuemax="100"
			aria-valuenow={props.value}
		>
			<Show
				when={props.value != null}
				fallback={
					<div class="progress-bar__fill progress-bar__fill--indeterminate" />
				}
			>
				<div
					class="progress-bar__fill progress-bar__fill--determinate"
					style={{ width: `${percentage()}%` }}
				/>
			</Show>
		</div>
	);
}
