import { For } from 'solid-js';
import { FsEntry } from '../types';
import { EntryRow } from './EntryRow';
import './EntryList.css';

interface EntryListProps {
  entries: FsEntry[];
  selectedIndex: number | null;
  onSelect: (index: number) => void;
  onActivate: (entry: FsEntry) => void;
  onOpenInWindow?: (entry: FsEntry) => void;
  onClearSelection: () => void;
  onKeyDown: (e: KeyboardEvent) => void;
  onContextMenu?: (entry: FsEntry, e: MouseEvent) => void;
  onMultiSelect?: (index: number) => void;
  onRangeSelect?: (index: number) => void;
  multiSelected?: (index: number) => boolean;
  onDragStart?: (entry: FsEntry, e: DragEvent) => void;
  onDragOver?: (entry: FsEntry, e: DragEvent) => void;
  onDragEnter?: (entry: FsEntry, e: DragEvent) => void;
  onDragLeave?: (entry: FsEntry, e: DragEvent) => void;
  onDrop?: (entry: FsEntry, e: DragEvent) => void;
  dragOverPath?: string | null;
  draggingPath?: string | null;
  onDragEnd?: (entry: FsEntry, e: DragEvent) => void;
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
            multiSelected={props.multiSelected?.(index())}
            dragOver={props.dragOverPath === entry.path}
            dragging={props.draggingPath === entry.path}
            onSelect={() => props.onSelect(index())}
            onActivate={() => props.onActivate(entry)}
            onOpenInWindow={props.onOpenInWindow ? () => props.onOpenInWindow!(entry) : undefined}
            onContextMenu={entry.entry_type !== 'directory' ? (e: MouseEvent) => props.onContextMenu?.(entry, e) : undefined}
            onMultiSelect={() => props.onMultiSelect?.(index())}
            onRangeSelect={() => props.onRangeSelect?.(index())}
            onDragStart={props.onDragStart}
            onDragEnd={props.onDragEnd}
            onDragOver={props.onDragOver}
            onDragEnter={props.onDragEnter}
            onDragLeave={props.onDragLeave}
            onDrop={props.onDrop}
          />
        )}
      </For>
      {props.entries.length === 0 && (
        <div class="entry-list__empty">This directory is empty</div>
      )}
    </div>
  );
}
