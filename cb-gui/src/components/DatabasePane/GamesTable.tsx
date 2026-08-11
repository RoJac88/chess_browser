import { createMemo } from 'solid-js';
import type { ColumnDef, GameRecord, SortState } from '../../types';
import { DataTable } from './DataTable';
import type { DataTableColumn } from './DataTable';

interface GamesTableProps {
  allGames: GameRecord[];
  displayIds: number[];
  selection: Set<number>;
  lastClickedIndex: number | null;
  columns: ColumnDef[];
  sortState: SortState;
  onSortChange: (column: keyof GameRecord) => void;
  onSelectionChange: (keys: Set<number>, lastClickedIndex: number | null) => void;
  onColumnResize: (key: string, width: number) => void;
  onActivate: (id: number) => void;
  onDeleteKey: () => void;
  onCopyKey: () => void;
  onPasteKey: () => void;
}

export function GamesTable(props: GamesTableProps) {
  const gameMap = createMemo(() => new Map(props.allGames.map((g) => [g.id, g])));

  const rows = createMemo(() =>
    props.displayIds
      .map((id) => gameMap().get(id))
      .filter((g): g is GameRecord => g != null)
  );

  const columns = createMemo<DataTableColumn<GameRecord>[]>(() =>
    props.columns.map((c) => ({
      key: c.key,
      label: c.label,
      width: c.width,
      sortable: c.sortable,
      render: (g) => (g[c.key] != null ? String(g[c.key]) : ''),
    }))
  );

  const getCellClass = (game: GameRecord, col: DataTableColumn<GameRecord>) => {
    if (col.key !== 'result') return '';
    const r = game.result;
    if (r === '1-0') return 'data-table__cell--result-w';
    if (r === '0-1') return 'data-table__cell--result-b';
    if (r === '1/2-1/2') return 'data-table__cell--result-d';
    return '';
  };

  return (
    <DataTable<GameRecord, number>
      rows={rows()}
      getKey={(g) => g.id}
      columns={columns()}
      multiSelect
      selectedKeys={props.selection}
      lastClickedIndex={props.lastClickedIndex}
      onSelectionChange={props.onSelectionChange}
      onActivate={props.onActivate}
      sortState={props.sortState}
      onSortChange={(key) => props.onSortChange(key as keyof GameRecord)}
      onColumnResize={props.onColumnResize}
      getCellClass={getCellClass}
      getRowClass={(g) => (g.deleted ? 'data-table__row--deleted' : '')}
      onDeleteKey={props.onDeleteKey}
      onCopyKey={props.onCopyKey}
      onPasteKey={props.onPasteKey}
    />
  );
}
