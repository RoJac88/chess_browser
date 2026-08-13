import { Root, Portal, Overlay, Content } from '@kobalte/core/dialog';
import type { JSX } from 'solid-js';

interface ModalProps {
  onClose: () => void;
  busy?: boolean;
  ariaLabel?: string;
  wide?: boolean;
  class?: string;
  children?: JSX.Element;
}

export function Modal(props: ModalProps) {
  return (
    <Root
      open
      onOpenChange={(open) => {
        if (!open && !props.busy) props.onClose();
      }}
    >
      <Portal>
        <Overlay class="dialog-overlay" />
        <Content
          class={`dialog ${props.wide ? 'dialog--wide' : ''} ${props.class ?? ''}`.trim()}
          aria-label={props.ariaLabel}
        >
          {props.children}
        </Content>
      </Portal>
    </Root>
  );
}
