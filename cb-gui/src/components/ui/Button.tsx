import { Button as KobalteButton } from '@kobalte/core/button';
import { splitProps } from 'solid-js';
import type { JSX } from 'solid-js';

export type ButtonVariant = 'default' | 'cancel' | 'primary' | 'danger';

interface ButtonProps {
  variant?: ButtonVariant;
  class?: string;
  classList?: JSX.CustomAttributes<HTMLButtonElement>['classList'];
  disabled?: boolean;
  title?: string;
  type?: 'button' | 'submit' | 'reset';
  onClick?: JSX.EventHandlerUnion<HTMLButtonElement, MouseEvent>;
  children?: JSX.Element;
}

export function Button(props: ButtonProps) {
  const [local, others] = splitProps(props, ['variant', 'class', 'classList', 'children']);

  return (
    <KobalteButton
      as="button"
      class={`btn ${local.variant && local.variant !== 'default' ? `btn--${local.variant}` : ''} ${local.class ?? ''}`.trim()}
      classList={local.classList}
      {...others}
    >
      {local.children}
    </KobalteButton>
  );
}
