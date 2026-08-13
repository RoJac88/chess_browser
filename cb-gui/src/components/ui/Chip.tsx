import { Badge } from '@kobalte/core/badge';
import type { JSX } from 'solid-js';
import './Chip.css';

interface ChipProps {
  label: string;
  locked?: boolean;
  lockIcon?: JSX.Element;
  children: JSX.Element;
  class?: string;
}

export function Chip(props: ChipProps) {
  return (
    <Badge class={`ui-chip ${props.class ?? ''}`.trim()}>
      <span class="ui-chip__label">
        {props.label}
        {props.locked && <span class="ui-chip__lock">{props.lockIcon}</span>}
      </span>
      <span class="ui-chip__value">{props.children}</span>
    </Badge>
  );
}
