import type { JSX } from "solid-js";
import { onMount, splitProps } from "solid-js";
import { useFormFieldControl } from "./FormField";

export interface TextInputProps
	extends Omit<JSX.InputHTMLAttributes<HTMLInputElement>, "size"> {
	/** Control size; "lg" is for the single most important input of a dialog. */
	size?: "sm" | "md" | "lg";
	/** Initial focus target when shown inside a Modal. */
	autofocus?: boolean;
}

/** Text-like input (text, date, search…) styled as a shared control and
 * linked to the label of an enclosing FormField. */
export function TextInput(props: TextInputProps) {
	const [local, others] = splitProps(props, [
		"size",
		"autofocus",
		"class",
		"ref",
	]);
	const field = useFormFieldControl("for");
	let el: HTMLInputElement | undefined;
	// Covers inputs that appear after their dialog opened (e.g. a new row);
	// at open time Modal also honors data-autofocus.
	onMount(() => {
		if (local.autofocus) el?.focus();
	});
	return (
		<input
			type="text"
			id={field?.id}
			{...others}
			ref={(node) => {
				el = node;
				const ref = local.ref;
				if (typeof ref === "function") ref(node);
			}}
			class={`text-input ${local.size && local.size !== "md" ? `text-input--${local.size}` : ""} ${local.class ?? ""}`.trim()}
			data-autofocus={local.autofocus ? "" : undefined}
		/>
	);
}
