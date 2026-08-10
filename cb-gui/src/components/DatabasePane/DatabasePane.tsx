import { createSignal, createMemo, createEffect, Show } from 'solid-js';
import type { GameRecord, GameFilter, SortState, OpenDatabase, EntityEntry, PgnParseError } from '../../types';
import { DEFAULT_COLUMNS } from '../../types';
import { listGames, filterGames, listPlayers, listEvents, pgnListGames, extractError } from '../../commands';
import type { CommandError } from '../../commands';
import { DatabaseTabs } from './DatabaseTabs';
import type { DatabaseTab } from './DatabaseTabs';
import { EntityList } from './EntityList';
import { GamesToolbar } from './GamesToolbar';
import { GamesTable } from './GamesTable';
import { FilterDialog } from './FilterDialog';
import { EditPanel } from './EditPanel';
import { StatusBar } from './StatusBar';
import { loadColumnWidths, saveColumnWidths, hashString } from '../../utils';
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
  const [activeTab, setActiveTab] = createSignal<DatabaseTab>('games');
  const [players, setPlayers] = createSignal<EntityEntry[]>([]);
  const [events, setEvents] = createSignal<EntityEntry[]>([]);
  const [playersLoading, setPlayersLoading] = createSignal(false);
  const [eventsLoading, setEventsLoading] = createSignal(false);
  const [columnWidths, setColumnWidths] = createSignal<Record<string, number>>(loadColumnWidths());
  const [pgnErrors, setPgnErrors] = createSignal<PgnParseError[]>([]);

  const isPgn = () => props.database.kind === 'pgn';

  const availableTabs = (): DatabaseTab[] =>
    isPgn() ? ['games'] : ['games', 'players', 'events'];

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
    setActiveTab('games');
    setPlayers([]);
    setEvents([]);
    setPgnErrors([]);
    setPlayersLoading(true);
    setEventsLoading(true);

    const loadGames = isPgn() ? pgnListGames(path) : listGames(path);
    loadGames
      .then((result) => {
        if (gen !== loadGeneration) return;
        if (isPgn() && 'errors' in result) {
          setAllGames(result.games);
          setFilteredGames(result.games);
          setPgnErrors(result.errors);
        } else {
          setAllGames(result as GameRecord[]);
          setFilteredGames(result as GameRecord[]);
        }
      })
      .catch((err) => {
        if (gen !== loadGeneration) return;
        setLoadError(extractError(err));
      })
      .finally(() => {
        if (gen === loadGeneration) setLoading(false);
      });

    if (isPgn()) {
      setPlayersLoading(false);
      setEventsLoading(false);
      return;
    }

    listPlayers(path)
      .then((entries) => {
        if (gen === loadGeneration) setPlayers(entries);
      })
      .catch(() => {})
      .finally(() => {
        if (gen === loadGeneration) setPlayersLoading(false);
      });

    listEvents(path)
      .then((entries) => {
        if (gen === loadGeneration) setEvents(entries);
      })
      .catch(() => {})
      .finally(() => {
        if (gen === loadGeneration) setEventsLoading(false);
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

  const handleSelectionChange = (keys: Set<number>, lastClicked: number | null) => {
    setSelection(keys);
    setLastClickedIndex(lastClicked);
  };

  const handleActivate = (id: number) => {
    const dbPath = encodeURIComponent(props.database.path);
    const format = isPgn() ? '&format=pgn' : '';
    const url = `/index.html?db=${dbPath}&game=${id}${format}`;
    const title = `Game #${id}`;
    const label = isPgn()
      ? `game-pgn-${hashString(props.database.path)}-${id}`
      : `game-${id}`;
    import('@tauri-apps/api/webviewWindow').then(({ WebviewWindow }) => {
      new WebviewWindow(label, {
        url,
        title,
        width: 1000,
        height: 700,
        center: true,
      });
    });
  };

  const handleOpenPlayer = (player: EntityEntry) => {
    setActiveTab('games');
    setActiveFilter({ player: player.name });
  };

  const handleOpenEvent = (event: EntityEntry) => {
    setActiveTab('games');
    setActiveFilter({ event: event.name });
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

  const columns = () =>
    DEFAULT_COLUMNS.filter((c) => c.visible).map((c) => ({
      ...c,
      width: columnWidths()[c.key] ?? c.width,
    }));

  const handleColumnResize = (key: string, width: number) => {
    setColumnWidths((prev) => {
      const next = { ...prev, [key]: width };
      saveColumnWidths(next);
      return next;
    });
  };

  return (
    <div class="database-pane">
      <DatabaseTabs value={activeTab()} onChange={setActiveTab} availableTabs={availableTabs()} />
      <Show when={pgnErrors().length > 0}>
        <div class="database-pane__pgn-warning" role="alert">
          <span class="database-pane__pgn-warning-text">
            {pgnErrors().length} game{pgnErrors().length !== 1 ? 's' : ''} could not be parsed and {pgnErrors().length !== 1 ? 'are' : 'is'} not shown.
          </span>
          <button
            class="database-pane__pgn-warning-close"
            onClick={() => setPgnErrors([])}
          >
            Dismiss
          </button>
        </div>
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
        <div
          class="database-pane__tab-content"
          classList={{ 'database-pane__tab-content--active': activeTab() === 'games' }}
        >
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
            showFilter={!isPgn()}
            showCreateGame={!isPgn()}
            showDelete={!isPgn()}
          />
          <Show when={filterOpen()}>
            <FilterDialog
              initialFilter={activeFilter()}
              onClose={() => setFilterOpen(false)}
              onApply={(filter) => setActiveFilter(filter)}
            />
          </Show>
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
                onSelectionChange={handleSelectionChange}
                onColumnResize={handleColumnResize}
                onActivate={handleActivate}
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
        </div>
        <Show when={availableTabs().includes('players')}>
          <div
            class="database-pane__tab-content"
            classList={{ 'database-pane__tab-content--active': activeTab() === 'players' }}
          >
            <Show when={playersLoading()} fallback={
              <EntityList entries={players()} onActivate={handleOpenPlayer} emptyMessage="No players found" countLabel="players" />
            }>
              <div class="database-pane__loading">
                <span class="database-pane__loading-spinner" aria-hidden="true" />
                Loading players...
              </div>
            </Show>
          </div>
        </Show>
        <Show when={availableTabs().includes('events')}>
          <div
            class="database-pane__tab-content"
            classList={{ 'database-pane__tab-content--active': activeTab() === 'events' }}
          >
            <Show when={eventsLoading()} fallback={
              <EntityList entries={events()} onActivate={handleOpenEvent} emptyMessage="No events found" showYears countLabel="events" />
            }>
              <div class="database-pane__loading">
                <span class="database-pane__loading-spinner" aria-hidden="true" />
                Loading events...
              </div>
            </Show>
          </div>
        </Show>
      </Show>
    </div>
  );
}
