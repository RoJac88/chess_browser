import { For } from 'solid-js';
import { FsEntry } from '../types';
import { EntryRow } from './EntryRow';
import './EntryList.css';

interface EntryListProps {
  entries: FsEntry[];
  selectedIndex: number | null;
  onSelect: (index: number) => void;
  onActivate: (entry: FsEntry) => void;
  onClearSelection: () => void;
  onKeyDown: (e: KeyboardEvent) => void;
}

export function EntryList(props: EntryListProps) {
  const handleContainerClick = (e: MouseEvent) => {
    if (e.target === e.currentTarget) {
      props.onClearSelection();
    }
  };

  return (
    <div
      class="entry-list"
      tabIndex={0}
      onClick={handleContainerClick}
      onKeyDown={props.onKeyDown}
    >
      <For each={props.entries}>
        {(entry, index) => (
          <EntryRow
            entry={entry}
            selected={props.selectedIndex === index()}
            onSelect={() => props.onSelect(index())}
            onActivate={() => props.onActivate(entry)}
          />
        )}
      </For>
      {props.entries.length === 0 && (
        <div class="entry-list__empty">This directory is empty</div>
      )}
    </div>
  );
}
