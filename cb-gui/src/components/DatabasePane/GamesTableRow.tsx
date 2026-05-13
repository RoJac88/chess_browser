import { For } from 'solid-js';
import type { ColumnDef, GameRecord } from '../../types';
import './GamesTableRow.css';

interface GamesTableRowProps {
  game: GameRecord;
  columns: ColumnDef[];
  selected: boolean;
  onSelect: (e: MouseEvent) => void;
  onActivate: () => void;
  style?: string;
}

export function GamesTableRow(props: GamesTableRowProps) {
  const resultClass = () => {
    const r = props.game.result;
    if (r === '1-0') return 'games-table-row__cell--result-w';
    if (r === '0-1') return 'games-table-row__cell--result-b';
    if (r === '1/2-1/2') return 'games-table-row__cell--result-d';
    return '';
  };

  return (
    <div
      class="games-table-row"
      classList={{ 'games-table-row--selected': props.selected }}
      style={props.style}
      onClick={props.onSelect}
      onDblClick={props.onActivate}
    >
      <For each={props.columns}>
        {(col) => {
          const value = props.game[col.key];
          const display = value != null ? String(value) : '';
          return (
            <div
              class="games-table-row__cell"
              classList={{
                [resultClass()]: col.key === 'result',
              }}
              style={`width: ${col.width}px; min-width: ${col.width}px; max-width: ${col.width}px`}
            >
              {display}
            </div>
          );
        }}
      </For>
    </div>
  );
}
