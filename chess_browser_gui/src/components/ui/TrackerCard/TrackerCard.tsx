import type { JSX } from "solid-js";
import { For, Show } from "solid-js";
import { ChevronRightIcon } from "../../icons";
import "./TrackerCard.css";

export type TrackerCardVariant = "success" | "warning" | "neutral" | "danger";

export interface TrackerCardStat {
	label: string;
	value: string;
	variant?: "warning";
	title?: string;
}

export interface TrackerCardBadge {
	label: string;
	variant: TrackerCardVariant;
}

export function TrackerCard(props: {
	name: string;
	providerLabel?: string;
	resourceLabel?: string;
	status: { variant: TrackerCardVariant; label: string };
	badges?: TrackerCardBadge[];
	target?: string;
	stats?: TrackerCardStat[];
	checkbox?: JSX.Element;
	fields?: JSX.Element;
	trailing?: JSX.Element;
	onClick?: () => void;
	chevron?: boolean;
	class?: string;
	title?: string;
}) {
	return (
		<div
			class={`tcard tcard--${props.status.variant} ${props.onClick ? "tcard--clickable" : ""} ${props.class ?? ""}`.trim()}
			onClick={props.onClick}
			title={props.title}
			onKeyDown={
				props.onClick
					? (event) => {
							if (event.target !== event.currentTarget) return;
							if (event.key === "Enter" || event.key === " ") {
								props.onClick?.();
							}
						}
					: undefined
			}
			role={props.onClick ? "button" : undefined}
			tabIndex={props.onClick ? 0 : undefined}
		>
			<Show when={props.checkbox}>{props.checkbox}</Show>
			<div class="tcard__fields">
				<div class="tcard__header">
					<span class="tcard__name">{props.name}</span>
					<Show when={props.providerLabel}>
						<span class="tcard__context">{props.providerLabel}</span>
					</Show>
					<Show when={props.resourceLabel}>
						<span class="tcard__context">{props.resourceLabel}</span>
					</Show>
					<span class="tcard__status">
						<span class="tcard__status-dot" />
						{props.status.label}
					</span>
					<Show when={props.badges}>
						<For each={props.badges}>
							{(badge) => (
								<span
									class={`tcard__status tcard__status--badge tcard__status--${badge.variant}`}
								>
									{badge.label}
								</span>
							)}
						</For>
					</Show>
				</div>
				<Show when={props.fields}>{props.fields}</Show>
				<Show when={props.target}>
					<span class="tcard__target">{props.target}</span>
				</Show>
				<Show when={props.stats && props.stats.length > 0}>
					<div class="tcard__stats">
						<For each={props.stats ?? []}>
							{(stat) => (
								<div
									class={`tcard__stat ${stat.variant === "warning" ? "tcard__stat--warning" : ""}`}
									title={stat.title}
								>
									<span class="tcard__stat-label">{stat.label}</span>
									<span class="tcard__stat-value">{stat.value}</span>
								</div>
							)}
						</For>
					</div>
				</Show>
			</div>
			<Show when={props.trailing}>
				<div class="tcard__actions">{props.trailing}</div>
			</Show>
			<Show when={props.chevron}>
				<span class="tcard__chevron">
					<ChevronRightIcon size={12} />
				</span>
			</Show>
		</div>
	);
}
