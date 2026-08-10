import { createSignal, Show } from 'solid-js';
import { Button } from '@kobalte/core/button';
import './GamesToolbar.css';

interface GamesToolbarProps {
  filterOpen: boolean;
  editOpen: boolean;
  filterActive: boolean;
  selectionCount: number;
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
  const [isArmed, setIsArmed] = createSignal(false);
  let armTimer: ReturnType<typeof setTimeout> | undefined;

  const handleDeleteClick = () => {
    if (isArmed()) {
      clearTimeout(armTimer);
      setIsArmed(false);
      props.onDelete();
    } else {
      setIsArmed(true);
      armTimer = setTimeout(() => setIsArmed(false), 2000);
    }
  };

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
          disabled={props.selectionCount === 0}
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
            classList={{ 'games-toolbar__button--armed': isArmed() }}
            disabled={props.selectionCount === 0}
            onClick={handleDeleteClick}
          >
            <Show when={isArmed()} fallback="Delete">
              Delete {props.selectionCount} game{props.selectionCount !== 1 ? 's' : ''}?
            </Show>
          </Button>
        </Show>
      </div>
    </div>
  );
}
