import { createSignal, createMemo, createEffect, Show } from 'solid-js';
import { SearchIcon, CloseIcon } from '../icons';
import type { EntityEntry, SortState } from '../../types';
import { DataTable } from './DataTable';
import type { DataTableColumn } from './DataTable';
import { StatusBar } from '../ui/StatusBar';
import { loadColumnWidths, saveColumnWidths } from '../../utils';
import { toolbarIconSize } from '../../uiPreferences';
import './EntityList.css';

const MIN_QUERY_LENGTH = 2;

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
  const [sortState, setSortState] = createSignal<SortState<string>>({
    column: 'name',
    direction: 'asc',
  });
  const [columnWidths, setColumnWidths] = createSignal<Record<string, number>>(loadColumnWidths());
  const [query, setQuery] = createSignal('');
  let searchInputRef: HTMLInputElement | undefined;

  createEffect(() => {
    props.entries;
    query();
    setSelection(new Set<string>());
    setLastClickedIndex(null);
  });

  const normalizedQuery = createMemo(() => query().trim().toLowerCase());
  const querying = createMemo(() => normalizedQuery().length >= MIN_QUERY_LENGTH);

  const filteredEntries = createMemo(() => {
    const q = normalizedQuery();
    if (!querying()) return props.entries;
    return props.entries.filter((e) => e.name.toLowerCase().includes(q));
  });

  const sortedEntries = createMemo(() => {
    const sort = sortState();
    const entries = filteredEntries().slice();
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

  const emptyText = () =>
    querying() ? `No ${props.countLabel} match` : (props.emptyMessage ?? 'No entries');

  const submitSearch = () => {
    requestAnimationFrame(() => searchInputRef?.focus());
  };

  return (
    <div class="entity-list">
      <div class="entity-list__search">
        <input
          ref={searchInputRef}
          class="entity-list__search-input"
          type="text"
          placeholder={`Search ${props.countLabel}…`}
          aria-label={`Search ${props.countLabel}`}
          value={query()}
          onInput={(e) => setQuery(e.currentTarget.value)}
          onKeyDown={(e) => {
            if (e.key === 'Enter') submitSearch();
          }}
        />
        <Show when={query() !== ''}>
          <button
            class="entity-list__search-clear"
            type="button"
            aria-label="Clear search"
            onClick={() => setQuery('')}
          >
            <CloseIcon size={toolbarIconSize(14)} />
          </button>
        </Show>
        <button
          class="entity-list__search-trigger"
          classList={{ 'entity-list__search-trigger--active': query() !== '' }}
          type="button"
          aria-label={`Search ${props.countLabel}`}
          title={`Search ${props.countLabel}`}
          onClick={submitSearch}
        >
          <SearchIcon size={toolbarIconSize(16)} />
        </button>
      </div>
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
        emptyMessage={emptyText()}
        footer={
          <StatusBar
            totalCount={props.entries.length}
            filteredCount={filteredEntries().length}
            selectedCount={selection().size}
            filterActive={querying()}
            countLabel={props.countLabel}
          />
        }
      />
    </div>
  );
}
