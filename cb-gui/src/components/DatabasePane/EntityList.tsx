import { createSignal, createMemo, createEffect } from 'solid-js';
import type { EntityEntry } from '../../types';
import { DataTable } from './DataTable';
import type { DataTableColumn, DataTableSortState } from './DataTable';
import { loadColumnWidths, saveColumnWidths } from '../../utils';

interface EntityListProps {
  entries: EntityEntry[];
  emptyMessage?: string;
  showYears?: boolean;
  countLabel: string;
  onActivate: (entry: EntityEntry) => void;
}

function formatYears(entry: EntityEntry): string {
  if (entry.yearFrom == null && entry.yearTo == null) return '—';
  if (entry.yearFrom === entry.yearTo) return String(entry.yearFrom ?? entry.yearTo);
  return `${entry.yearFrom ?? '?'}–${entry.yearTo ?? '?'}`;
}

function compareEntries(a: EntityEntry, b: EntityEntry, column: string): number {
  if (column === 'name') {
    return a.name.toLowerCase().localeCompare(b.name.toLowerCase());
  }
  if (column === 'years') {
    const af = a.yearFrom ?? null;
    const bf = b.yearFrom ?? null;
    if (af == null && bf == null) return 0;
    if (af == null) return 1;
    if (bf == null) return -1;
    if (af !== bf) return af - bf;
    const at = a.yearTo ?? null;
    const bt = b.yearTo ?? null;
    if (at == null && bt == null) return 0;
    if (at == null) return 1;
    if (bt == null) return -1;
    return at - bt;
  }
  return a.games - b.games;
}

export function EntityList(props: EntityListProps) {
  const [selection, setSelection] = createSignal<Set<string>>(new Set());
  const [lastClickedIndex, setLastClickedIndex] = createSignal<number | null>(null);
  const [sortState, setSortState] = createSignal<DataTableSortState>({
    column: 'name',
    direction: 'asc',
  });
  const [columnWidths, setColumnWidths] = createSignal<Record<string, number>>(loadColumnWidths());

  createEffect(() => {
    props.entries;
    setSelection(new Set<string>());
    setLastClickedIndex(null);
  });

  const sortedEntries = createMemo(() => {
    const sort = sortState();
    const entries = props.entries.slice();
    entries.sort((a, b) => {
      const cmp = compareEntries(a, b, sort.column);
      return sort.direction === 'asc' ? cmp : -cmp;
    });
    return entries;
  });

  const columns = createMemo<DataTableColumn<EntityEntry>[]>(() => {
    const widths = columnWidths();
    const cols: DataTableColumn<EntityEntry>[] = [
      {
        key: 'name',
        label: 'Name',
        width: widths.name ?? 240,
        sortable: true,
        render: (e) => e.name,
      },
    ];
    if (props.showYears) {
      cols.push({
        key: 'years',
        label: 'Years',
        width: widths.years ?? 110,
        sortable: true,
        render: formatYears,
      });
    }
    cols.push({
      key: 'games',
      label: 'Games',
      width: widths.games ?? 96,
      align: 'right',
      sortable: true,
      render: (e) => e.games.toLocaleString(),
    });
    return cols;
  });

  const handleSortChange = (key: string) => {
    setSortState((prev) => {
      if (prev.column === key) {
        return { column: key, direction: prev.direction === 'asc' ? 'desc' : 'asc' };
      }
      return { column: key, direction: 'asc' };
    });
  };

  const handleColumnResize = (key: string, width: number) => {
    setColumnWidths((prev) => {
      const next = { ...prev, [key]: width };
      saveColumnWidths(next);
      return next;
    });
  };

  const footerText = () => `${props.entries.length.toLocaleString()} ${props.countLabel}`;

  return (
    <DataTable<EntityEntry, string>
      rows={sortedEntries()}
      getKey={(e) => e.name}
      columns={columns()}
      selectedKeys={selection()}
      lastClickedIndex={lastClickedIndex()}
      onSelectionChange={(keys, last) => {
        setSelection(new Set(keys));
        setLastClickedIndex(last);
      }}
      onActivate={(name) => {
        const entry = props.entries.find((e) => e.name === name);
        if (entry) props.onActivate(entry);
      }}
      sortState={sortState()}
      onSortChange={handleSortChange}
      onColumnResize={handleColumnResize}
      emptyMessage={props.emptyMessage ?? 'No entries'}
      footerText={footerText()}
    />
  );
}
