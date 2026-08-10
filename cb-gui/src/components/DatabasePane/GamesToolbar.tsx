import { Show } from 'solid-js';
import { Button } from '@kobalte/core/button';
import './GamesToolbar.css';

interface GamesToolbarProps {
  filterOpen: boolean;
  editOpen: boolean;
  filterActive: boolean;
  selectionCount: number;
  restoreMode: boolean;
  deleting: boolean;
  editDisabled?: boolean;
  onToggleFilter: () => void;
  onToggleEdit: () => void;
  onClearFilter: () => void;
  onDelete: () => void;
  onCreateGame: () => void;
  dbName: string;
  showFilter?: boolean;
  showCreateGame?: boolean;
  showDelete?: boolean;
}

export function GamesToolbar(props: GamesToolbarProps) {
  return (
    <div class="games-toolbar">
      <span class="games-toolbar__title">{props.dbName}</span>
      <div class="games-toolbar__actions">
        <Show when={props.showFilter !== false}>
          <Button
            class="games-toolbar__button"
            classList={{ 'games-toolbar__button--filter-active': props.filterActive }}
            onClick={props.onToggleFilter}
          >
            Filter{props.filterActive ? ' ●' : ''}
          </Button>
          <Show when={props.filterActive}>
            <Button
              class="games-toolbar__button"
              onClick={props.onClearFilter}
            >
              Clear Filters
            </Button>
          </Show>
        </Show>
        <Button
          class="games-toolbar__button"
          disabled={props.selectionCount === 0 || props.deleting || props.editDisabled}
          onClick={props.onToggleEdit}
        >
          Edit
        </Button>
        <Show when={props.showCreateGame !== false}>
          <Button
            class="games-toolbar__button"
            onClick={props.onCreateGame}
          >
            + New Game
          </Button>
        </Show>
        <Show when={props.showDelete !== false}>
          <Button
            class="games-toolbar__button"
            disabled={props.selectionCount === 0 || props.deleting}
            onClick={props.onDelete}
          >
            {props.restoreMode
              ? `Restore ${props.selectionCount} game${props.selectionCount !== 1 ? 's' : ''}`
              : props.deleting
                ? 'Deleting...'
                : props.selectionCount > 0
                  ? `Delete ${props.selectionCount} game${props.selectionCount !== 1 ? 's' : ''}`
                  : 'Delete'}
          </Button>
        </Show>
      </div>
    </div>
  );
}
