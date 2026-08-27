import type { JSX } from "solid-js";
import { Show, splitProps } from "solid-js";
import "./Section.css";

export type SectionVariant = "default" | "divider";

interface SectionProps
	extends Omit<JSX.HTMLAttributes<HTMLDivElement>, "title"> {
	title?: JSX.Element;
	description?: JSX.Element;
	variant?: SectionVariant;
	children?: JSX.Element;
}

export function Section(props: SectionProps) {
	const [local, others] = splitProps(props, [
		"title",
		"description",
		"variant",
		"class",
		"classList",
		"children",
	]);

	return (
		<div
			class={`section ${local.variant === "divider" ? "section--divider" : ""} ${local.class ?? ""}`.trim()}
			classList={local.classList}
			{...others}
		>
			<Show when={local.title !== undefined}>
				<h3 class="section__title">{local.title}</h3>
			</Show>
			<Show when={local.description !== undefined}>
				<p class="section__description">{local.description}</p>
			</Show>
			{local.children}
		</div>
	);
}
