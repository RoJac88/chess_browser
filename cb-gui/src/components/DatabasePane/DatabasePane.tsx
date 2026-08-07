import { createSignal, createMemo, createEffect, Show } from 'solid-js';
import type { GameRecord, GameFilter, SortState, OpenDatabase } from '../../types';
import { DEFAULT_COLUMNS } from '../../types';
import { listGames, filterGames, extractError } from '../../commands';
import type { CommandError } from '../../commands';
import { GamesToolbar } from './GamesToolbar';
import { GamesTable } from './GamesTable';
import { FilterDialog } from './FilterDialog';
import { EditPanel } from './EditPanel';
import { StatusBar } from './StatusBar';
import './DatabasePane.css';

interface DatabasePaneProps {
  database: OpenDatabase;
  onClose: () => void;
}

function hasFilter(f: GameFilter): boolean {
  return Object.entries(f).some(([k, v]) => {
    if (k === 'ignoreColors') return v === true;
    if (Array.isArray(v)) return v.length > 0;
    return v != null && v !== '' && !(typeof v === 'number' && isNaN(v));
  });
}

function applySort(games: GameRecord[], sort: SortState): GameRecord[] {
  return games.slice().sort((a, b) => {
    const aVal = a[sort.column];
    const bVal = b[sort.column];
    let cmp = 0;
    if (aVal == null && bVal == null) cmp = 0;
    else if (aVal == null) cmp = 1;
    else if (bVal == null) cmp = -1;
    else if (typeof aVal === 'string' && typeof bVal === 'string') cmp = aVal.localeCompare(bVal);
    else if (typeof aVal === 'number' && typeof bVal === 'number') cmp = aVal - bVal;
    else cmp = String(aVal).localeCompare(String(bVal));
    return sort.direction === 'asc' ? cmp : -cmp;
  }) as GameRecord[];
}

export function DatabasePane(props: DatabasePaneProps) {
  const [allGames, setAllGames] = createSignal<GameRecord[]>([]);
  const [filteredGames, setFilteredGames] = createSignal<GameRecord[]>([]);
  const [filterLoading, setFilterLoading] = createSignal(false);
  const [activeFilter, setActiveFilter] = createSignal<GameFilter>({});
  const [loadError, setLoadError] = createSignal<CommandError | null>(null);
  const [loading, setLoading] = createSignal(true);
  const [sortState, setSortState] = createSignal<SortState>({ column: 'date', direction: 'desc' });
  const [selection, setSelection] = createSignal<Set<number>>(new Set());
  const [lastClickedIndex, setLastClickedIndex] = createSignal<number | null>(null);
  const [filterOpen, setFilterOpen] = createSignal(false);
  const [editOpen, setEditOpen] = createSignal(false);

  let loadGeneration = 0;

  createEffect(() => {
    const gen = ++loadGeneration;
    const path = props.database.path;

    setLoading(true);
    setLoadError(null);
    setAllGames([]);
    setFilteredGames([]);
    setSelection(new Set<number>());
    setLastClickedIndex(null);
    setActiveFilter({});

    listGames(path)
      .then((games) => {
        if (gen !== loadGeneration) return;
        setAllGames(games);
        setFilteredGames(games);
      })
      .catch((err) => {
        if (gen !== loadGeneration) return;
        setLoadError(extractError(err));
      })
      .finally(() => {
        if (gen === loadGeneration) setLoading(false);
      });
  });

  createEffect(() => {
    const filter = activeFilter();
    const gen = loadGeneration;
    if (!hasFilter(filter)) {
      setFilteredGames(allGames());
      setFilterLoading(false);
      return;
    }
    setFilterLoading(true);
    filterGames(props.database.path, filter)
      .then((games) => {
        if (gen === loadGeneration) setFilteredGames(games);
      })
      .catch(() => {
        if (gen === loadGeneration) setFilteredGames(allGames());
      })
      .finally(() => {
        if (gen === loadGeneration) setFilterLoading(false);
      });
  });

  const derived = createMemo(() => {
    const sorted = applySort(filteredGames(), sortState());
    return {
      filtered: filteredGames(),
      sorted,
      displayIds: sorted.map((g) => g.id),
      filterActive: hasFilter(activeFilter()),
    };
  });

  const sortedFilteredIds = () => derived().displayIds;
  const filterActive = () => derived().filterActive;

  const selectedGames = createMemo(() =>
    allGames().filter((g) => selection().has(g.id))
  );

  const handleSortChange = (column: keyof GameRecord) => {
    setSortState((prev) => {
      if (prev.column === column) {
        return { column, direction: prev.column === column && prev.direction === 'asc' ? 'desc' : 'asc' };
      }
      return { column, direction: 'asc' };
    });
  };

  const handleSelect = (id: number, event: MouseEvent) => {
    const ids = sortedFilteredIds();
    const currentIndex = ids.indexOf(id);
    if (event.shiftKey && lastClickedIndex() != null) {
      const from = Math.min(lastClickedIndex()!, currentIndex);
      const to = Math.max(lastClickedIndex()!, currentIndex);
      const range = ids.slice(from, to + 1);
      setSelection(new Set(range));
    } else if (event.ctrlKey || event.metaKey) {
      setSelection((prev) => {
        const next = new Set(prev);
        if (next.has(id)) next.delete(id);
        else next.add(id);
        return next;
      });
    } else {
      setSelection(new Set([id]));
      setLastClickedIndex(currentIndex);
    }
  };

  const handleArrowNav = (direction: 'up' | 'down', fromIndex: number | null) => {
    const ids = sortedFilteredIds();
    if (ids.length === 0) return;

    let nextIndex: number;
    if (fromIndex == null || fromIndex < 0) {
      nextIndex = direction === 'down' ? 0 : ids.length - 1;
    } else {
      nextIndex = direction === 'down'
        ? Math.min(fromIndex + 1, ids.length - 1)
        : Math.max(fromIndex - 1, 0);
    }

    setSelection(new Set([ids[nextIndex]]));
    setLastClickedIndex(nextIndex);
  };

  const handleActivate = (id: number) => {
    const dbPath = encodeURIComponent(props.database.path);
    const url = `/index.html?db=${dbPath}&game=${id}`;
    const title = `Game #${id}`;
    import('@tauri-apps/api/webviewWindow').then(({ WebviewWindow }) => {
      new WebviewWindow(`game-${id}`, {
        url,
        title,
        width: 1000,
        height: 700,
        center: true,
      });
    });
  };

  const handleClearSelection = () => {
    setSelection(new Set<number>());
    setLastClickedIndex(null);
  };

  const handleSelectAll = () => {
    setSelection(new Set<number>(sortedFilteredIds()));
  };

  const handleToggleFilter = () => {
    setFilterOpen((prev) => !prev);
  };

  const handleToggleEdit = () => {
    setEditOpen((prev) => !prev);
  };

  const handleClearFilter = () => {
    setActiveFilter({});
  };

  const handleDelete = () => {
    // noop — real deletion in next phase
  };

  const handleCreate = () => {
    const today = new Date();
    const y = today.getFullYear();
    const m = String(today.getMonth() + 1).padStart(2, '0');
    const d = String(today.getDate()).padStart(2, '0');
    const dateStr = `${y}.${m}.${d}`;
    const maxId = allGames().reduce((max, g) => Math.max(max, g.id), -1);

    const newGame: GameRecord = {
      id: maxId + 1,
      white: '',
      black: '',
      white_elo: null,
      black_elo: null,
      event: '',
      site: '',
      date: dateStr,
      date_year: y,
      date_month: today.getMonth() + 1,
      date_day: today.getDate(),
      round: '',
      result: '*',
      moves: 0,
    };

    setAllGames((prev) => [...prev, newGame]);
    setSelection(new Set([newGame.id]));
    setEditOpen(true);
    setActiveFilter({});
  };

  const handleSave = (updates: Partial<GameRecord>) => {
    const sel = selection();
    setAllGames((prev) =>
      prev.map((g) => (sel.has(g.id) ? { ...g, ...updates } : g))
    );
    setEditOpen(false);
  };

  const columns = () => DEFAULT_COLUMNS.filter((c) => c.visible);

  return (
    <div class="database-pane">
      <GamesToolbar
        filterOpen={filterOpen()}
        editOpen={editOpen()}
        filterActive={filterActive()}
        selectionCount={selection().size}
        onToggleFilter={handleToggleFilter}
        onToggleEdit={handleToggleEdit}
        onClearFilter={handleClearFilter}
        onDelete={handleDelete}
        onCreateGame={handleCreate}
        dbName={props.database.name}
      />
      <Show when={filterOpen()}>
        <FilterDialog
          initialFilter={activeFilter()}
          onClose={() => setFilterOpen(false)}
          onApply={(filter) => setActiveFilter(filter)}
        />
      </Show>
      <Show when={loadError()}>
        {(err) => (
          <div class="database-pane__error" role="alert">
            <span class="database-pane__error-message">
              <span class="database-pane__error-title">
                {err().code === 'incompatible_version' ? 'Incompatible database' : 'Failed to load games'}
              </span>
              {err().message}
            </span>
            <button class="database-pane__error-close" onClick={props.onClose}>Close</button>
          </div>
        )}
      </Show>
      <Show when={!loadError()}>
        <div class="database-pane__table-area">
          <Show when={loading()}>
            <div class="database-pane__loading">
              <span class="database-pane__loading-spinner" aria-hidden="true" />
              Loading games...
            </div>
          </Show>
          <Show when={!loading() && filterLoading()}>
            <div class="database-pane__loading">
              <span class="database-pane__loading-spinner" aria-hidden="true" />
              Filtering games...
            </div>
          </Show>
          <Show when={!loading() && !filterLoading()}>
            <GamesTable
              allGames={allGames()}
              displayIds={sortedFilteredIds()}
              selection={selection()}
              columns={columns()}
              sortState={sortState()}
              lastClickedIndex={lastClickedIndex()}
              onSortChange={handleSortChange}
              onSelect={handleSelect}
              onActivate={handleActivate}
              onClearSelection={handleClearSelection}
              onSelectAll={handleSelectAll}
              onArrowNav={handleArrowNav}
              selectedGameCount={selection().size}
            />
          </Show>
          <Show when={editOpen() && selection().size > 0}>
            <EditPanel
              selectedGames={selectedGames()}
              onSave={handleSave}
              onClose={() => setEditOpen(false)}
            />
          </Show>
        </div>
        <StatusBar
          totalCount={allGames().length}
          filteredCount={derived().filtered.length}
          selectedCount={selection().size}
          filterActive={filterActive()}
          loading={loading()}
          filterLoading={filterLoading()}
        />
      </Show>
    </div>
  );
}
