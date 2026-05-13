import { createMemo, For } from 'solid-js';
import { Button } from '@kobalte/core/button';
import type { ColumnDef, GameRecord, SortState } from '../../types';
import './GamesTableHeader.css';

interface GamesTableHeaderProps {
  columns: ColumnDef[];
  sortState: SortState;
  onSortChange: (column: keyof GameRecord) => void;
}

export function GamesTableHeader(props: GamesTableHeaderProps) {
  const headerCols = createMemo(() => {
    const col = props.sortState.column;
    const dir = props.sortState.direction;
    return props.columns.map((c) => ({
      col: c,
      isSorted: col === c.key,
      indicator: col === c.key ? (dir === 'asc' ? ' ▲' : ' ▼') : '',
    }));
  });

  return (
    <div class="games-table-header">
      <For each={headerCols()}>
        {(h) => {
          const col = h.col;
          return (
            <div
              class="games-table-header__cell"
              style={`width: ${col.width}px; min-width: ${col.width}px; max-width: ${col.width}px`}
            >
              {col.sortable ? (
                <Button
                  class="games-table-header__button"
                  classList={{ 'games-table-header__button--active': h.isSorted }}
                  onClick={() => props.onSortChange(col.key)}
                >
                  {col.label}{h.indicator}
                </Button>
              ) : (
                col.label
              )}
            </div>
          );
        }}
      </For>
    </div>
  );
}
