import type { JSX } from "solid-js";
import { For, Show } from "solid-js";
import { Badge, type BadgeVariant } from "../Badge";
import "./TrackerCard.css";

export interface TrackerCardStatus {
	variant: BadgeVariant;
	label: string;
}

/** One piece of the detail line; pieces are joined with a middle dot. */
export interface TrackerCardDetail {
	text: string;
	/** Tooltip, e.g. the absolute time behind "2 hours ago". */
	title?: string;
}

/**
 * A tracker in a list: name and status, what it follows, a line of
 * details, an optional filter summary and, when the last run failed, the
 * error itself. Clicking the card (or Enter/Space on it) runs `onClick`.
 */
export function TrackerCard(props: {
	name: string;
	/** Omit for a healthy tracker with nothing to report. */
	status?: TrackerCardStatus;
	/** "Lichess player · @DrNykterstein". */
	source: string;
	details?: TrackerCardDetail[];
	/** Active filters, already summarised. */
	filters?: string;
	error?: string | null;
	trailing?: JSX.Element;
	onClick?: () => void;
	class?: string;
}) {
	return (
		<div
			class={`tcard ${props.error ? "tcard--error" : ""} ${props.onClick ? "tcard--clickable" : ""} ${props.class ?? ""}`.trim()}
			onClick={props.onClick}
			onKeyDown={
				props.onClick
					? (event) => {
							if (event.target !== event.currentTarget) return;
							if (event.key === "Enter" || event.key === " ") {
								event.preventDefault();
								props.onClick?.();
							}
						}
					: undefined
			}
			role={props.onClick ? "button" : undefined}
			tabIndex={props.onClick ? 0 : undefined}
		>
			<div class="tcard__main">
				<div class="tcard__header">
					<span class="tcard__name">{props.name}</span>
					<Show when={props.status}>
						{(status) => (
							<Badge variant={status().variant}>{status().label}</Badge>
						)}
					</Show>
				</div>
				<span class="tcard__source">{props.source}</span>
				<Show when={(props.details?.length ?? 0) > 0}>
					<span class="tcard__details">
						<For each={props.details}>
							{(detail) => <span title={detail.title}>{detail.text}</span>}
						</For>
					</span>
				</Show>
				<Show when={props.filters}>
					<span class="tcard__filters" title={props.filters}>
						{props.filters}
					</span>
				</Show>
				<Show when={props.error}>
					<span class="tcard__error">{props.error}</span>
				</Show>
			</div>
			<Show when={props.trailing}>
				{/* Buttons here act on their own, not as a click on the card. */}
				<div
					class="tcard__actions"
					onClick={(event) => event.stopPropagation()}
					onKeyDown={(event) => event.stopPropagation()}
				>
					{props.trailing}
				</div>
			</Show>
		</div>
	);
}
