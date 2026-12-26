import type { OpeningName } from "../../commands";
import "./OpeningLabel.css";

/** An opening's ECO code and name on one line; a long name is cut short
 * with an ellipsis and shown whole in the tooltip. */
export function OpeningLabel(props: { opening: OpeningName; class?: string }) {
	return (
		<span
			class={props.class ? `opening-label ${props.class}` : "opening-label"}
			title={`${props.opening.eco} ${props.opening.name}`}
		>
			<span class="opening-label__eco">{props.opening.eco}</span>
			<span class="opening-label__name">{props.opening.name}</span>
		</span>
	);
}
