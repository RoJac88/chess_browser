import { Show } from 'solid-js';
import { Button } from '@kobalte/core/button';
import { FilterIcon, ClearFilterIcon, NewGameIcon, OpenGameIcon, CopyIcon, PasteIcon, DeleteIcon, ClipboardPlusIcon } from '../icons';
import { toolbarIconSize } from '../../uiPreferences';
import './GamesToolbar.css';

interface GamesToolbarProps {
  filterOpen: boolean;
  filterActive: boolean;
  selectionCount: number;
  restoreMode: boolean;
  deleting: boolean;
  onToggleFilter: () => void;
  onClearFilter: () => void;
  onDelete: () => void;
  onCreateGame: () => void;
  onOpenGame: () => void;
  onCopy: () => void;
  onPaste: () => void;
  onAppendToScratch: () => void;
  showFilter?: boolean;
  showCreateGame?: boolean;
  showDelete?: boolean;
}

export function GamesToolbar(props: GamesToolbarProps) {
  return (
    <div class="games-toolbar">
      <div class="games-toolbar__actions">
        <Show when={props.showFilter !== false}>
          <Button
            class="games-toolbar__button"
            classList={{ 'games-toolbar__button--active': props.filterActive }}
            onClick={props.onToggleFilter}
            title="Filter games"
            aria-label="Filter games"
            aria-pressed={props.filterOpen}
          >
            <FilterIcon size={toolbarIconSize(20)} />
          </Button>
          <Button
            class="games-toolbar__button"
            classList={{ 'games-toolbar__button--clear-active': props.filterActive }}
            disabled={!props.filterActive}
            onClick={props.onClearFilter}
            title="Clear filters"
            aria-label="Clear filters"
          >
            <ClearFilterIcon size={toolbarIconSize(20)} />
          </Button>
        </Show>
        <Show when={props.showCreateGame !== false}>
          <Button
            class="games-toolbar__button"
            onClick={props.onCreateGame}
            title="New game"
            aria-label="New game"
          >
            <NewGameIcon size={toolbarIconSize(20)} />
          </Button>
        </Show>
        <Button
          class="games-toolbar__button"
          disabled={props.selectionCount === 0}
          onClick={props.onOpenGame}
          title="Open selected game"
          aria-label="Open selected game"
        >
          <OpenGameIcon size={toolbarIconSize(20)} />
        </Button>
        <Button
          class="games-toolbar__button"
          disabled={props.selectionCount === 0}
          onClick={props.onCopy}
          title="Copy selected games"
          aria-label="Copy selected games"
        >
          <CopyIcon size={toolbarIconSize(20)} />
        </Button>
        <Button
          class="games-toolbar__button"
          disabled={props.selectionCount === 0}
          onClick={props.onAppendToScratch}
          title="Append selected games to app scratch"
          aria-label="Append selected games to app scratch"
        >
          <ClipboardPlusIcon size={toolbarIconSize(20)} />
        </Button>
        <Button
          class="games-toolbar__button"
          onClick={props.onPaste}
          title="Paste games from clipboard"
          aria-label="Paste games from clipboard"
        >
          <PasteIcon size={toolbarIconSize(20)} />
        </Button>
        <Show when={props.showDelete !== false}>
          <Button
            class="games-toolbar__button games-toolbar__button--delete"
            classList={{ 'games-toolbar__button--restore': props.restoreMode }}
            disabled={props.selectionCount === 0 || props.deleting}
            onClick={props.onDelete}
            title={props.restoreMode ? 'Restore selected games' : props.deleting ? 'Deleting...' : 'Delete selected games'}
            aria-label={props.restoreMode ? 'Restore selected games' : 'Delete selected games'}
          >
            <DeleteIcon size={toolbarIconSize(20)} />
            <Show when={props.selectionCount > 0}>
              <span class="games-toolbar__badge">{props.selectionCount}</span>
            </Show>
          </Button>
        </Show>
      </div>
    </div>
  );
}
