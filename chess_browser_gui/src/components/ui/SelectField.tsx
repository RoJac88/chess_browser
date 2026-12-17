import {
	Select,
	type SelectRootItemComponentProps,
} from "@kobalte/core/select";
import { splitProps } from "solid-js";
import { useFormFieldControl } from "./FormField";
import "./SelectField.css";

export interface SelectFieldProps<T> {
	options: T[];
	optionValue:
		| keyof Exclude<T, null>
		| ((option: Exclude<T, null>) => string | number);
	optionTextValue?:
		| keyof Exclude<T, null>
		| ((option: Exclude<T, null>) => string);
	optionLabel: (option: T) => string;
	placeholder?: string;
	value: T | null;
	onChange: (value: T | null) => void;
	ariaLabel?: string;
	disabled?: boolean;
	class?: string;
}

export function SelectField<T>(props: SelectFieldProps<T>) {
	const [local, others] = splitProps(props, [
		"options",
		"optionValue",
		"optionTextValue",
		"optionLabel",
		"placeholder",
		"value",
		"onChange",
		"ariaLabel",
		"disabled",
		"class",
	]);

	// Kobalte owns the trigger's id, so link to a FormField label by reference.
	const field = useFormFieldControl("labelledby");

	const itemComponent = (itemProps: SelectRootItemComponentProps<T>) => (
		<Select.Item item={itemProps.item} class="select-field__item">
			<Select.ItemLabel class="select-field__item-label">
				{local.optionLabel(itemProps.item.rawValue)}
			</Select.ItemLabel>
			<Select.ItemIndicator class="select-field__item-indicator">
				✓
			</Select.ItemIndicator>
		</Select.Item>
	);

	return (
		<Select<T>
			{...others}
			class={local.class ? `select-field ${local.class}` : "select-field"}
			options={local.options}
			optionValue={local.optionValue}
			optionTextValue={local.optionTextValue}
			placeholder={local.placeholder}
			itemComponent={itemComponent}
			value={local.value}
			onChange={local.onChange}
			disabled={local.disabled}
			sameWidth
		>
			<Select.Trigger
				class="select-field__trigger"
				aria-label={local.ariaLabel}
				aria-labelledby={local.ariaLabel ? undefined : field?.labelId}
			>
				<Select.Value<T> class="select-field__value">
					{(state) =>
						state.selectedOption()
							? local.optionLabel(state.selectedOption())
							: ""
					}
				</Select.Value>
				<Select.Icon class="select-field__icon">
					<svg
						class="select-field__chevron"
						viewBox="0 0 16 16"
						width="12"
						height="12"
						aria-hidden="true"
					>
						<path
							d="M3 6l5 5 5-5"
							fill="none"
							stroke="currentColor"
							stroke-width="1.5"
							stroke-linecap="round"
							stroke-linejoin="round"
						/>
					</svg>
				</Select.Icon>
			</Select.Trigger>
			<Select.Portal>
				<Select.Content class="select-field__content">
					<Select.Listbox class="select-field__listbox" />
				</Select.Content>
			</Select.Portal>
		</Select>
	);
}
