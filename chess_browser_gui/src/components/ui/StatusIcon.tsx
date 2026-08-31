import { Match, Switch } from "solid-js";
import "./StatusIcon.css";

export type StatusIconKind = "success" | "warning" | "danger";

interface StatusIconProps {
	kind: StatusIconKind;
	class?: string;
}

/**
 * Small currentColor status glyphs for use inside badges; the color comes
 * from the badge variant (success/warning/danger).
 */
export function StatusIcon(props: StatusIconProps) {
	return (
		<svg
			class={`status-icon ${props.class ?? ""}`}
			viewBox="0 0 24 24"
			fill="none"
			stroke="currentColor"
			stroke-width="2.5"
			stroke-linecap="round"
			stroke-linejoin="round"
			aria-hidden="true"
		>
			<Switch>
				<Match when={props.kind === "success"}>
					<circle cx="12" cy="12" r="10" />
					<path d="m8 12.5 2.7 2.7L16.5 9" />
				</Match>
				<Match when={props.kind === "warning"}>
					<path d="M10.29 3.86 1.82 18a2 2 0 0 0 1.71 3h16.94a2 2 0 0 0 1.71-3L13.71 3.86a2 2 0 0 0-3.42 0z" />
					<path d="M12 9v4" />
					<path d="M12 17h.01" />
				</Match>
				<Match when={props.kind === "danger"}>
					<circle cx="12" cy="12" r="10" />
					<path d="m15 9-6 6" />
					<path d="m9 9 6 6" />
				</Match>
			</Switch>
		</svg>
	);
}
