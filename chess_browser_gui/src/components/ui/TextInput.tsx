import type { JSX } from "solid-js";
import { onMount, Show, splitProps } from "solid-js";
import { useFormFieldControl } from "./FormField";

export interface TextInputProps
	extends Omit<JSX.InputHTMLAttributes<HTMLInputElement>, "size"> {
	/** Control size; "lg" is for the single most important input of a dialog. */
	size?: "sm" | "md" | "lg";
	/** Initial focus target when shown inside a Modal. */
	autofocus?: boolean;
	/** Fixed text drawn inside the field before the value, e.g. a URL
	 * prefix. Not part of the value. */
	leading?: JSX.Element;
}

/** Text-like input (text, date, search…) styled as a shared control and
 * linked to the label of an enclosing FormField. */
export function TextInput(props: TextInputProps) {
	const [local, others] = splitProps(props, [
		"size",
		"autofocus",
		"leading",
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
	const input = (
		<input
			type="text"
			id={field?.id}
			aria-invalid={field?.invalid() ? "true" : undefined}
			aria-describedby={field?.invalid() ? field.errorId : undefined}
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
	return (
		<Show when={local.leading} fallback={input}>
			{/* Clicking the prefix focuses the input, as if it were one field. */}
			<div
				class={`text-input-group ${local.size && local.size !== "md" ? `text-input-group--${local.size}` : ""}`.trim()}
				onMouseDown={(event) => {
					if (event.target !== el) {
						event.preventDefault();
						el?.focus();
					}
				}}
			>
				<span class="text-input-group__prefix" aria-hidden="true">
					{local.leading}
				</span>
				{input}
			</div>
		</Show>
	);
}
