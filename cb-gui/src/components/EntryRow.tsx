import { Button } from '@kobalte/core/button';
import { FsEntry } from '../types';
import { DatabaseIcon, DirectoryIcon, PgnFileIcon } from './icons';
import { toolbarIconSize } from '../uiPreferences';
import type { JSX } from 'solid-js';
import './EntryRow.css';

interface EntryRowProps {
  entry: FsEntry;
  selected: boolean;
  multiSelected?: boolean;
  dragOver?: boolean;
  dragging?: boolean;
  onSelect: () => void;
  onActivate: () => void;
  onOpenInWindow?: () => void;
  onContextMenu?: (e: MouseEvent) => void;
  onMultiSelect?: () => void;
  onRangeSelect?: () => void;
  onDragStart?: (entry: FsEntry, e: DragEvent) => void;
  onDragEnd?: (entry: FsEntry, e: DragEvent) => void;
  onDragOver?: (entry: FsEntry, e: DragEvent) => void;
  onDragEnter?: (entry: FsEntry, e: DragEvent) => void;
  onDragLeave?: (entry: FsEntry, e: DragEvent) => void;
  onDrop?: (entry: FsEntry, e: DragEvent) => void;
}

function iconFor(type: FsEntry['entry_type']): JSX.Element {
  switch (type) {
    case 'database':
      return <DatabaseIcon size={toolbarIconSize(14)} />;
    case 'directory':
      return <DirectoryIcon size={toolbarIconSize(14)} />;
    case 'pgn_file':
      return <PgnFileIcon size={toolbarIconSize(14)} />;
  }
}

export function EntryRow(props: EntryRowProps) {
  const handleClick = (e: MouseEvent) => {
    if (e.ctrlKey || e.metaKey) {
      if (props.entry.entry_type === 'database' || props.entry.entry_type === 'pgn_file') {
        props.onMultiSelect?.();
      }
      return;
    }
    if (e.shiftKey) {
      if (props.entry.entry_type === 'database' || props.entry.entry_type === 'pgn_file') {
        props.onRangeSelect?.();
      }
      return;
    }
    props.onSelect();
    if (props.entry.entry_type === 'database' || props.entry.entry_type === 'pgn_file') {
      props.onActivate();
    }
  };

  const handleDragOver = (e: DragEvent) => {
    if (props.entry.entry_type === 'database') {
      e.preventDefault();
      e.dataTransfer!.dropEffect = 'copy';
      props.onDragOver?.(props.entry, e);
    }
  };

  const handleDrop = (e: DragEvent) => {
    if (props.entry.entry_type === 'database') {
      e.preventDefault();
      props.onDrop?.(props.entry, e);
    }
  };

  const button = (
    <Button
      class="entry-row"
      classList={{
        'entry-row--selected': props.selected,
        'entry-row--multi-selected': props.multiSelected,
        'entry-row--drag-over': props.dragOver,
        'entry-row--dragging': props.dragging,
      }}
      data-entry-type={props.entry.entry_type}
      onClick={handleClick}
      onDblClick={props.entry.entry_type === 'database' ? props.onOpenInWindow : props.onActivate}
      onContextMenu={props.onContextMenu}
      onDragOver={handleDragOver}
      onDragEnter={props.onDragEnter ? (e: DragEvent) => props.onDragEnter!(props.entry, e) : undefined}
      onDragLeave={props.onDragLeave ? (e: DragEvent) => props.onDragLeave!(props.entry, e) : undefined}
      onDrop={handleDrop}
      draggable={props.entry.entry_type === 'database' ? true : undefined}
      onDragStart={props.entry.entry_type === 'database' ? (e: DragEvent) => props.onDragStart?.(props.entry, e) : undefined}
      onDragEnd={props.entry.entry_type === 'database' ? (e: DragEvent) => props.onDragEnd?.(props.entry, e) : undefined}
    >
      <span class="entry-row__icon">{iconFor(props.entry.entry_type)}</span>
      <span class="entry-row__name">{props.entry.name}</span>
    </Button>
  );

  if (props.entry.entry_type === 'pgn_file') {
    return (
      <div
        draggable={true}
        class="entry-row"
        classList={{
          'entry-row--selected': props.selected,
          'entry-row--multi-selected': props.multiSelected,
          'entry-row--dragging': props.dragging,
        }}
        data-entry-type="pgn_file"
        onClick={handleClick}
        onDblClick={props.onOpenInWindow}
        onContextMenu={props.onContextMenu}
        onDragStart={(e: DragEvent) => props.onDragStart?.(props.entry, e)}
        onDragEnd={(e: DragEvent) => props.onDragEnd?.(props.entry, e)}
      >
        <span class="entry-row__icon">{iconFor(props.entry.entry_type)}</span>
        <span class="entry-row__name">{props.entry.name}</span>
      </div>
    );
  }

  return button;
}
