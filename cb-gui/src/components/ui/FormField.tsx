import { splitProps } from 'solid-js';
import type { JSX } from 'solid-js';

interface FormFieldProps {
  label: string;
  for?: string;
  class?: string;
  children?: JSX.Element;
}

export function FormField(props: FormFieldProps) {
  const [local, others] = splitProps(props, ['label', 'for', 'class', 'children']);

  return (
    <div {...others} class={`form-field ${local.class ?? ''}`.trim()}>
      <label class="form-field__label" for={local.for}>
        {local.label}
      </label>
      {local.children}
    </div>
  );
}
