import { Button } from '@kobalte/core/button';
import { FsEntry } from '../types';
import './EntryRow.css';

interface EntryRowProps {
  entry: FsEntry;
  selected: boolean;
  onSelect: () => void;
  onActivate: () => void;
}

function iconFor(type: FsEntry['entry_type']): string {
  switch (type) {
    case 'database':
      return '⛃';
    case 'directory':
      return '📁';
    case 'pgn_file':
      return '♟';
  }
}

export function EntryRow(props: EntryRowProps) {
  return (
    <Button
      class="entry-row"
      classList={{ 'entry-row--selected': props.selected }}
      data-entry-type={props.entry.entry_type}
      onClick={props.onSelect}
      onDblClick={props.onActivate}
    >
      <span class="entry-row__icon">{iconFor(props.entry.entry_type)}</span>
      <span class="entry-row__name">{props.entry.name}</span>
    </Button>
  );
}
