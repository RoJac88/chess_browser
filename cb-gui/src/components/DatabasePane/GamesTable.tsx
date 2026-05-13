import { createSignal, createMemo, createEffect, For } from 'solid-js';
import { createVirtualizer } from '@tanstack/solid-virtual';
import type { ColumnDef, GameRecord, SortState } from '../../types';
import { GamesTableRow } from './GamesTableRow';
import { GamesTableHeader } from './GamesTableHeader';
import './GamesTable.css';

const ROW_HEIGHT = 28;
const OVERSCAN = 8;

interface GamesTableProps {
  allGames: GameRecord[];
  displayIds: number[];
  selection: Set<number>;
  columns: ColumnDef[];
  sortState: SortState;
  lastClickedIndex: number | null;
  onSortChange: (column: keyof GameRecord) => void;
  onSelect: (id: number, event: MouseEvent) => void;
  onActivate: (id: number) => void;
  onClearSelection: () => void;
  onSelectAll: () => void;
  onArrowNav: (direction: 'up' | 'down', fromIndex: number | null) => void;
  selectedGameCount: number;
}

export function GamesTable(props: GamesTableProps) {
  let containerRef: HTMLDivElement | undefined;

  const [scrollTick, setScrollTick] = createSignal(0);

  const virtualizer = createVirtualizer({
    get count() { return props.displayIds.length },
    getScrollElement: () => containerRef ?? null,
    estimateSize: () => ROW_HEIGHT,
    overscan: OVERSCAN,
    onChange: () => setScrollTick(t => t + 1),
  });

  const gameMap = createMemo(() => new Map(props.allGames.map((g) => [g.id, g])));

  const visibleRows = createMemo(() => {
    props.displayIds;
    scrollTick();
    const ids = props.displayIds;
    return virtualizer.getVirtualItems().map((item) => {
      const gameId = ids[item.index];
      return {
        item,
        gameId,
        game: gameMap().get(gameId),
      };
    });
  });

  createEffect(() => {
    const idx = props.lastClickedIndex;
    if (idx != null && idx >= 0 && idx < props.displayIds.length) {
      virtualizer.scrollToIndex(idx, { align: 'auto' });
    }
  });

  const handleKeyDown = (e: KeyboardEvent) => {
    const ids = props.displayIds;
    if (ids.length === 0) return;

    switch (e.key) {
      case 'ArrowDown':
        e.preventDefault();
        props.onArrowNav('down', props.lastClickedIndex);
        break;
      case 'ArrowUp':
        e.preventDefault();
        props.onArrowNav('up', props.lastClickedIndex);
        break;
      case 'Enter':
        e.preventDefault();
        if (props.selection.size > 0) {
          const selectedId = props.selection.values().next().value!;
          props.onActivate(selectedId);
        }
        break;
      case 'Escape':
        e.preventDefault();
        props.onClearSelection();
        break;
      case 'a':
      case 'A':
        if (e.ctrlKey || e.metaKey) {
          e.preventDefault();
          props.onSelectAll();
        }
        break;
    }
  };

  const handleContainerClick = (e: MouseEvent) => {
    const target = e.target as HTMLElement;
    if (target === containerRef || target.classList.contains('games-table__spacer')) {
      props.onClearSelection();
    }
  };

  return (
    <div class="games-table-wrapper">
      <GamesTableHeader
        columns={props.columns}
        sortState={props.sortState}
        onSortChange={props.onSortChange}
      />
      <div
        class="games-table"
        ref={containerRef}
        tabIndex={0}
        onKeyDown={handleKeyDown}
        onClick={handleContainerClick}
      >
        <div
          class="games-table__spacer"
          style={{ height: `${virtualizer.getTotalSize()}px`, position: 'relative' }}
        >
          <For each={visibleRows()}>
            {(row) => {
              if (!row.game) return null;
              return (
                <GamesTableRow
                  game={row.game}
                  columns={props.columns}
                  selected={props.selection.has(row.gameId)}
                  onSelect={(e) => props.onSelect(row.gameId, e)}
                  onActivate={() => props.onActivate(row.gameId)}
                  style={`position: absolute; top: ${row.item.start}px; width: 100%;`}
                />
              );
            }}
          </For>
        </div>
      </div>
    </div>
  );
}
