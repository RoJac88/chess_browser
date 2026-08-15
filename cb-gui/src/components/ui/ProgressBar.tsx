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
			<div
				class="progress-bar__fill"
				classList={{ "progress-bar__fill--indeterminate": props.value == null }}
				style={{ width: props.value == null ? undefined : `${percentage()}%` }}
			/>
		</div>
	);
}
