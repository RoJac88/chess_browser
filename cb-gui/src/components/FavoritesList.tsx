import { For, Show } from 'solid-js';
import { Button } from '@kobalte/core/button';
import type { FavoriteEntry, FsEntry } from '../types';
import { DatabaseIcon, DirectoryIcon, ErrorIcon, PgnFileIcon, StarIcon } from './icons';
import { toolbarIconSize } from '../uiPreferences';
import type { JSX } from 'solid-js';
import './FavoritesList.css';

interface FavoritesListProps {
  favorites: FavoriteEntry[];
  selectedPath?: string | null;
  dragOverPath?: string | null;
  onActivate: (entry: FavoriteEntry) => void;
  onOpenInWindow?: (entry: FavoriteEntry) => void;
  onContextMenu: (entry: FavoriteEntry, e: MouseEvent) => void;
  onDragOver?: (entry: FavoriteEntry, e: DragEvent) => void;
  onDragEnter?: (entry: FavoriteEntry, e: DragEvent) => void;
  onDragLeave?: (entry: FavoriteEntry, e: DragEvent) => void;
  onDrop?: (entry: FavoriteEntry, e: DragEvent) => void;
  onDragStart?: (entry: FavoriteEntry, e: DragEvent) => void;
  onDragEnd?: (entry: FavoriteEntry, e: DragEvent) => void;
  draggingPath?: string | null;
}

function iconFor(type: FsEntry['entry_type']): JSX.Element {
  switch (type) {
    case 'database': return <DatabaseIcon size={toolbarIconSize(14)} />;
    case 'pgn_file': return <PgnFileIcon size={toolbarIconSize(14)} />;
    case 'directory': return <DirectoryIcon size={toolbarIconSize(14)} />;
  }
}

export function FavoritesList(props: FavoritesListProps) {
  const handleDragOver = (entry: FavoriteEntry, e: DragEvent) => {
    if (entry.entry_type === 'database') {
      e.preventDefault();
      e.dataTransfer!.dropEffect = 'copy';
      props.onDragOver?.(entry, e);
    }
  };

  const handleDrop = (entry: FavoriteEntry, e: DragEvent) => {
    if (entry.entry_type === 'database') {
      e.preventDefault();
      props.onDrop?.(entry, e);
    }
  };

  return (
    <div class="favorites-list">
      <div class="favorites-list__header"><StarIcon size={12} /> Favorites</div>
      <For each={props.favorites}>
        {(entry) => {
          const button = (
            <Button
              class="favorites-list__row"
              classList={{
                'favorites-list__row--selected': entry.path === props.selectedPath,
                'favorites-list__row--drag-over': props.dragOverPath === entry.path,
                'favorites-list__row--unavailable': entry.status !== 'available',
                'favorites-list__row--dragging': props.draggingPath === entry.path,
              }}
              data-entry-type={entry.entry_type}
              onClick={() => props.onActivate(entry)}
              onDblClick={entry.entry_type === 'database' || entry.entry_type === 'pgn_file'
                ? () => props.onOpenInWindow?.(entry)
                : undefined}
              onContextMenu={(e: MouseEvent) => props.onContextMenu(entry, e)}
              draggable={entry.entry_type === 'database'}
              onDragStart={entry.entry_type === 'database' ? (e: DragEvent) => props.onDragStart?.(entry, e) : undefined}
              onDragEnd={entry.entry_type === 'database' ? (e: DragEvent) => props.onDragEnd?.(entry, e) : undefined}
            >
              <Show when={entry.status !== 'available'}>
                <span class="favorites-list__warning" title={entry.error ?? 'Favorite is unavailable'} aria-label={entry.error ?? 'Favorite is unavailable'}>
                  <ErrorIcon size={12} />
                </span>
              </Show>
              <span class="favorites-list__icon">{iconFor(entry.entry_type)}</span>
              <span class="favorites-list__name">{entry.name}</span>
            </Button>
          );

          if (entry.entry_type === 'database') {
            return (
              <div
                class="favorites-list__drop-wrapper"
                onDragOver={(e: DragEvent) => handleDragOver(entry, e)}
                onDragEnter={props.onDragEnter ? (e: DragEvent) => { props.onDragEnter!(entry, e); } : undefined}
                onDragLeave={props.onDragLeave ? (e: DragEvent) => { props.onDragLeave!(entry, e); } : undefined}
                onDrop={(e: DragEvent) => handleDrop(entry, e)}
              >
                {button}
              </div>
            );
          }

          return button;
        }}
      </For>
      <Show when={props.favorites.length === 0}>
        <div class="favorites-list__empty">No favorites</div>
      </Show>
    </div>
  );
}
