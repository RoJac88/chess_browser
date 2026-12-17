import type { JSX } from "solid-js";
import {
	createContext,
	createSignal,
	createUniqueId,
	Show,
	splitProps,
	useContext,
} from "solid-js";
import "./FormField.css";

/**
 * How a control inside a FormField takes its label:
 * - "for": the control is a native labelable element (input, button) and
 *   uses `id`, so the label is linked with `for` and clicking it focuses.
 * - "labelledby": the control can't take our id (a library widget that
 *   manages its own) and references `labelId` with aria-labelledby.
 */
export type FormFieldLink = "for" | "labelledby";

interface FormFieldContextValue {
	id: string;
	labelId: string;
	/** Id of the error message; only rendered while `invalid()` is true. */
	errorId: string;
	invalid: () => boolean;
	link: (kind: FormFieldLink) => void;
}

const FormFieldContext = createContext<FormFieldContextValue>();

/**
 * For controls: the enclosing FormField's ids, after declaring how the
 * control links to the label. Undefined outside a FormField.
 */
export function useFormFieldControl(
	kind: FormFieldLink,
): FormFieldContextValue | undefined {
	const field = useContext(FormFieldContext);
	field?.link(kind);
	return field;
}

interface FormFieldProps
	extends Omit<JSX.HTMLAttributes<HTMLDivElement>, "title"> {
	label: JSX.Element;
	/** Help text under the control. */
	hint?: JSX.Element;
	/** Validation message under the control; replaces the hint while set. */
	error?: JSX.Element;
	/** A button (or similar) beside the control, at the same height. */
	action?: JSX.Element;
	children?: JSX.Element;
}

/**
 * The one labelled-field component: label, control row (control plus
 * optional action), and hint or error. The control fills the row unless it
 * is a compact number input.
 *
 * Controls that call useFormFieldControl get linked to the label. When
 * nothing links (a checkbox group, a custom widget), the row becomes a
 * group named by the label.
 */
export function FormField(props: FormFieldProps) {
	const [local, others] = splitProps(props, [
		"label",
		"hint",
		"error",
		"action",
		"class",
		"classList",
		"children",
	]);
	const id = createUniqueId();
	const labelId = `${id}-label`;
	const errorId = `${id}-error`;
	const invalid = () => !!local.error;
	const [link, setLink] = createSignal<FormFieldLink | null>(null);
	// Unlinked content (checkbox group, custom widget) becomes a group named
	// by the label. Spread as one object: role and name always go together.
	const groupAttrs = (): JSX.HTMLAttributes<HTMLDivElement> =>
		link() === null ? { role: "group", "aria-labelledby": labelId } : {};

	return (
		<FormFieldContext.Provider
			value={{ id, labelId, errorId, invalid, link: (kind) => setLink(kind) }}
		>
			<div
				class={`form-field ${local.class ?? ""}`.trim()}
				classList={{ ...local.classList, "form-field--invalid": invalid() }}
				{...others}
			>
				<label
					class="form-field__label"
					id={labelId}
					for={link() === "for" ? id : undefined}
				>
					{local.label}
				</label>
				<div class="form-field__row" {...groupAttrs()}>
					{local.children}
					<Show when={local.action}>{local.action}</Show>
				</div>
				<Show
					when={local.error}
					fallback={
						<Show when={local.hint}>
							<div class="form-field__hint">{local.hint}</div>
						</Show>
					}
				>
					<div class="form-field__error" id={errorId} role="alert">
						{local.error}
					</div>
				</Show>
			</div>
		</FormFieldContext.Provider>
	);
}
