import { Separator } from "@kobalte/core/separator";
import type { JSX } from "solid-js";
import "./Divider.css";

/**
 * Shared hairline divider wrapping Kobalte's `Separator`.
 */

export function Divider(props: {
	orientation?: "horizontal" | "vertical";
	class?: string;
}): JSX.Element {
	return (
		<Separator
			orientation={props.orientation ?? "horizontal"}
			class={`divider ${props.class ?? ""}`.trim()}
		/>
	);
}
