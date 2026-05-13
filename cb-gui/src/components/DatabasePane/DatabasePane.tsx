import { createSignal, createMemo, Show, onMount } from 'solid-js';
import type { GameRecord, GameFilter, SortState, OpenDatabase } from '../../types';
import { DEFAULT_COLUMNS } from '../../types';
import { listGames } from '../../commands';
import { GamesToolbar } from './GamesToolbar';
import { GamesTable } from './GamesTable';
import { FilterPanel } from './FilterPanel';
import { EditPanel } from './EditPanel';
import { StatusBar } from './StatusBar';
import './DatabasePane.css';

interface DatabasePaneProps {
  database: OpenDatabase;
  onClose: () => void;
}

function applyFilter(games: GameRecord[], filter: GameFilter): GameRecord[] {
  const hasFilter = Object.values(filter).some((v) => v != null && v !== '' && !(typeof v === 'number' && isNaN(v)));
  if (!hasFilter) return games;

  return games.filter((g) => {
    if (filter.player) {
      const p = filter.player.toLowerCase();
      if (!g.white.toLowerCase().includes(p) && !g.black.toLowerCase().includes(p)) return false;
    }
    if (filter.white) {
      if (!g.white.toLowerCase().includes(filter.white.toLowerCase())) return false;
    }
    if (filter.black) {
      if (!g.black.toLowerCase().includes(filter.black.toLowerCase())) return false;
    }
    if (filter.minElo != null) {
      if ((g.white_elo == null || g.white_elo < filter.minElo) &&
          (g.black_elo == null || g.black_elo < filter.minElo)) return false;
    }
    if (filter.maxElo != null) {
      if ((g.white_elo == null || g.white_elo > filter.maxElo) &&
          (g.black_elo == null || g.black_elo > filter.maxElo)) return false;
    }
    if (filter.event) {
      if (!g.event.toLowerCase().includes(filter.event.toLowerCase())) return false;
    }
    if (filter.result) {
      if (g.result !== filter.result) return false;
    }
    if (filter.yearFrom != null) {
      if (g.date_year == null || g.date_year < filter.yearFrom) return false;
    }
    if (filter.yearTo != null) {
      if (g.date_year == null || g.date_year > filter.yearTo) return false;
    }
    return true;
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
  const [activeFilter, setActiveFilter] = createSignal<GameFilter>({});

  onMount(async () => {
    try {
      const games = await listGames(props.database.path);
      setAllGames(games);
    } catch (err) {
      console.error('Failed to load games:', err);
    }
  });
  const [sortState, setSortState] = createSignal<SortState>({ column: 'date', direction: 'desc' });
  const [selection, setSelection] = createSignal<Set<number>>(new Set());
  const [lastClickedIndex, setLastClickedIndex] = createSignal<number | null>(null);
  const [filterOpen, setFilterOpen] = createSignal(false);
  const [editOpen, setEditOpen] = createSignal(false);

  const derived = createMemo(() => {
    const filtered = applyFilter(allGames(), activeFilter());
    const sorted = applySort(filtered, sortState());
    return {
      filtered,
      sorted,
      displayIds: sorted.map((g) => g.id),
      filterActive: Object.values(activeFilter()).some(
        (v) => v != null && v !== ''
      ),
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
        return { column, direction: prev.direction === 'asc' ? 'desc' : 'asc' };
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

  const handleFilterChange = (filter: GameFilter) => {
    setActiveFilter(filter);
    setLastClickedIndex(null);
  };

  const handleToggleFilter = () => {
    setFilterOpen((prev) => !prev);
  };

  const handleToggleEdit = () => {
    setEditOpen((prev) => !prev);
  };

  const handleDelete = () => {
    const sel = selection();
    setAllGames((prev) => prev.filter((g) => !sel.has(g.id)));
    setSelection(new Set<number>());
    setLastClickedIndex(null);
    setEditOpen(false);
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
        onDelete={handleDelete}
        onCreateGame={handleCreate}
        dbName={props.database.name}
      />
      <Show when={filterOpen()}>
        <FilterPanel
          onChange={handleFilterChange}
          onClose={() => setFilterOpen(false)}
          resultCount={derived().filtered.length}
          totalCount={allGames().length}
        />
      </Show>
      <div class="database-pane__table-area">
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
      />
    </div>
  );
}
