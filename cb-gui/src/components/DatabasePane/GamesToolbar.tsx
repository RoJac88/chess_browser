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
        <Button
          class="games-toolbar__button"
          disabled={props.selectionCount === 0}
          onClick={props.onToggleEdit}
        >
          Edit
        </Button>
        <Button
          class="games-toolbar__button"
          onClick={props.onCreateGame}
        >
          + New Game
        </Button>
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
      </div>
    </div>
  );
}
