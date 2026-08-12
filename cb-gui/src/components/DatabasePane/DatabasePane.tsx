import { createSignal, createMemo, createEffect, Show, onCleanup, batch } from 'solid-js';
import { listen } from '@tauri-apps/api/event';
import type { GameRecord, GameFilter, SortState, OpenDatabase, EntityEntry, PgnParseError } from '../../types';
import { DEFAULT_COLUMNS } from '../../types';
import { listGames, filterGames, listPlayers, listEvents, pgnListGames, deleteGames, restoreGames, pgnDeleteGames, extractError, copyGamesPgn, pasteFromClipboard, pasteGames, pasteGamesScratch, pasteGamesBoth, readClipboardText, appendGamesToScratchpad, getConfig } from '../../commands';
import type { IngestReport } from '../../commands';
import type { CommandError } from '../../commands';
import { showError, showSuccess } from '../../notify';
import { DatabaseTabs } from './DatabaseTabs';
import type { DatabaseTab } from './DatabaseTabs';
import { EntityList } from './EntityList';
import { GamesToolbar } from './GamesToolbar';
import { GamesTable } from './GamesTable';
import { ConfirmDeleteDialog } from './ConfirmDeleteDialog';
import { ClipboardSourceDialog } from './ClipboardSourceDialog';
import type { ClipboardSource } from './ClipboardSourceDialog';
import { FilterDialog } from './FilterDialog';
import { StatusBar } from './StatusBar';
import { StatusMessage } from '../ui/StatusMessage';
import { loadColumnWidths, saveColumnWidths, hashString, applyColumnDefaults, loadDefaultSortColumn, saveDefaultSortColumn, loadDefaultSortDirection, saveDefaultSortDirection, loadGameWindowSize, loadActiveTab, saveActiveTab } from '../../utils';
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
  const savedSortCol = loadDefaultSortColumn() as keyof GameRecord | null;
  const savedSortDir = loadDefaultSortDirection();
  const [sortState, setSortState] = createSignal<SortState>({
    column: savedSortCol && ['id', 'white', 'black', 'white_elo', 'black_elo', 'event', 'date', 'result', 'moves', 'site', 'round'].includes(savedSortCol) ? savedSortCol : 'date',
    direction: savedSortDir ?? 'desc',
  });
  const [selection, setSelection] = createSignal<Set<number>>(new Set());
  const [lastClickedIndex, setLastClickedIndex] = createSignal<number | null>(null);
  const [filterOpen, setFilterOpen] = createSignal(false);
  const savedTab = loadActiveTab();
  const [activeTab, setActiveTab] = createSignal<DatabaseTab>(
    savedTab === 'games' || savedTab === 'players' || savedTab === 'events' ? savedTab : 'games'
  );
  const [players, setPlayers] = createSignal<EntityEntry[]>([]);
  const [events, setEvents] = createSignal<EntityEntry[]>([]);
  const [playersLoading, setPlayersLoading] = createSignal(false);
  const [eventsLoading, setEventsLoading] = createSignal(false);
  const [columnWidths, setColumnWidths] = createSignal<Record<string, number>>(loadColumnWidths());
  const [columnDefaults, setColumnDefaults] = createSignal<{ key: string; visible?: boolean; width?: number }[]>([]);
  const [pgnErrors, setPgnErrors] = createSignal<PgnParseError[]>([]);
  const [deleteTarget, setDeleteTarget] = createSignal<number[] | null>(null);
  const [deleting, setDeleting] = createSignal(false);
  const [clipboardConflict, setClipboardConflict] = createSignal<{ systemCount: number; appCount: number } | null>(null);
  const [clipboardOsText, setClipboardOsText] = createSignal<string>('');
  const [pastingClipboard, setPastingClipboard] = createSignal(false);

  const isPgn = () => props.database.kind === 'pgn';

  const availableTabs = (): DatabaseTab[] =>
    isPgn() ? ['games'] : ['games', 'players', 'events'];

  let loadGeneration = 0;

  createEffect(() => {
    getConfig().then(config => {
      if (config.columns) {
        setColumnDefaults(config.columns);
      }
    }).catch(() => {});
  });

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
          batch(() => {
            setAllGames(result.games);
            setFilteredGames(result.games);
          });
          setPgnErrors(result.errors);
        } else {
          batch(() => {
            setAllGames(result as GameRecord[]);
            setFilteredGames(result as GameRecord[]);
          });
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

  const refreshGames = async () => {
    const gen = loadGeneration;
    try {
      const result = isPgn() ? await pgnListGames(props.database.path) : await listGames(props.database.path);
      if (gen !== loadGeneration) return;
      if (isPgn() && 'errors' in result) {
        batch(() => {
          setAllGames(result.games);
          setPgnErrors(result.errors);
        });
      } else {
        setAllGames(result as GameRecord[]);
      }
      setLoadError(null);
    } catch (err) {
      if (gen === loadGeneration) setLoadError(extractError(err));
    }
  };

  createEffect(() => {
    let unlisten: (() => void) | undefined;
    listen('db-purged', (event) => {
      const payload = event.payload as { path?: string };
      if (payload.path === props.database.path) {
        setSelection(new Set<number>());
        setDeleteTarget(null);
        refreshGames();
      }
    }).then((fn) => {
      unlisten = fn;
    });
    onCleanup(() => unlisten?.());
  });

  createEffect(() => {
    let unlisten: (() => void) | undefined;
    listen('games-changed', (event) => {
      const payload = event.payload as { path?: string };
      if (payload.path === props.database.path) {
        refreshGames();
      }
    }).then((fn) => {
      unlisten = fn;
    });
    onCleanup(() => unlisten?.());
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

  const selectedAllDeleted = createMemo(() => {
    if (isPgn()) return false;
    const sel = selectedGames();
    return sel.length > 0 && sel.every((g) => g.deleted);
  });

  const handleSortChange = (column: keyof GameRecord) => {
    setSortState((prev) => {
      if (prev.column === column) {
        return { column, direction: prev.column === column && prev.direction === 'asc' ? 'desc' : 'asc' };
      }
      return { column, direction: 'asc' };
    });
  };

  createEffect(() => {
    const s = sortState();
    saveDefaultSortColumn(s.column);
    saveDefaultSortDirection(s.direction);
  });

  createEffect(() => {
    saveActiveTab(activeTab());
  });

  const handleSelectionChange = (keys: Set<number>, lastClicked: number | null) => {
    setSelection(keys);
    setLastClickedIndex(lastClicked);
  };

  const handleActivate = (id: number) => {
    const game = allGames().find((g) => g.id === id);
    if (game?.deleted) return;
    const dbPath = encodeURIComponent(props.database.path);
    const format = isPgn() ? '&format=pgn' : '';
    const url = `/index.html?db=${dbPath}&game=${id}${format}`;
    const title = `Game #${id}`;
    const label = isPgn()
      ? `game-pgn-${hashString(props.database.path)}-${id}`
      : `game-${id}`;
    const size = loadGameWindowSize();
    import('@tauri-apps/api/webviewWindow').then(({ WebviewWindow }) => {
      new WebviewWindow(label, {
        url,
        title,
        width: size?.width ?? 1000,
        height: size?.height ?? 700,
        center: true,
      });
    });
  };

  const handleOpenSelectedGame = () => {
    const first = selection().values().next().value;
    if (first === undefined) return;
    handleActivate(first);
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

  const handleClearFilter = () => {
    setActiveFilter({});
  };

  const handleDelete = () => {
    const selected = selectedGames();
    if (selected.length === 0) return;

    if (isPgn()) {
      setDeleteTarget(selected.map((g) => g.id));
      return;
    }

    const toDelete = selected.filter((g) => !g.deleted).map((g) => g.id);
    const toRestore = selectedAllDeleted() ? selected.map((g) => g.id) : [];

    setAllGames((prev) =>
      prev.map((g) => {
        if (toDelete.includes(g.id)) return { ...g, deleted: true };
        if (toRestore.includes(g.id)) return { ...g, deleted: false };
        return g;
      })
    );

    const ops: { kind: 'delete' | 'restore'; promise: Promise<number> }[] = [];
    if (toDelete.length > 0) {
      ops.push({ kind: 'delete', promise: deleteGames(props.database.path, toDelete) });
    }
    if (toRestore.length > 0) {
      ops.push({ kind: 'restore', promise: restoreGames(props.database.path, toRestore) });
    }

    Promise.allSettled(ops.map((op) => op.promise)).then((results) => {
      const failed = results.some((r) => r.status === 'rejected');
      if (failed) {
        showError('Operation failed', 'Some changes could not be saved.');
        refreshGames();
        return;
      }
      for (let i = 0; i < results.length; i++) {
        const result = results[i];
        if (result.status !== 'fulfilled') continue;
        const count = result.value;
        if (ops[i].kind === 'delete' && count > 0) {
          showSuccess('Deleted', `${count} game${count !== 1 ? 's' : ''} deleted.`);
        } else if (ops[i].kind === 'restore' && count > 0) {
          showSuccess('Restored', `${count} game${count !== 1 ? 's' : ''} restored.`);
        }
      }
    });
  };

  const handleConfirmDelete = async () => {
    const ids = deleteTarget();
    if (!ids || ids.length === 0) return;
    setDeleting(true);
    try {
      const count = await pgnDeleteGames(props.database.path, ids);
      setDeleteTarget(null);
      setSelection(new Set<number>());
      await refreshGames();
      showSuccess('Deleted', `${count} game${count !== 1 ? 's' : ''} deleted from the PGN file.`);
    } catch (e) {
      showError('Delete failed', extractError(e).message);
      setDeleteTarget(null);
      await refreshGames();
    } finally {
      setDeleting(false);
    }
  };

  const handleCopy = async () => {
    const ids = [...selection()];
    if (ids.length === 0) return;
    try {
      const result = await copyGamesPgn(
        props.database.path,
        isPgn() ? 'pgn' : 'chess_browser',
        ids,
      );
      if (result.count === 0) {
        showError('Nothing to copy', 'No copyable games are selected.');
        return;
      }
      if (result.destination === 'system') {
        showSuccess('Copied', `${result.count} game${result.count !== 1 ? 's' : ''} copied to the clipboard.`);
      } else {
        showSuccess('Copied to app clipboard', `${result.count} game${result.count !== 1 ? 's' : ''} copied to the app clipboard, because the system clipboard could not hold them.`);
      }
    } catch (e) {
      showError('Copy failed', extractError(e).message);
    }
  };

  const handleAppendToScratch = async () => {
    const ids = [...selection()];
    if (ids.length === 0) return;
    try {
      const count = await appendGamesToScratchpad(
        props.database.path,
        isPgn() ? 'pgn' : 'chess_browser',
        ids,
      );
      if (count === 0) {
        showError('Nothing to append', 'No appendable games are selected.');
        return;
      }
      showSuccess('Appended to app scratch', `${count} game${count !== 1 ? 's' : ''} appended to the app scratch.`);
    } catch (e) {
      showError('Append failed', extractError(e).message);
    }
  };

  const showIngestReport = (report: IngestReport) => {
    const parts: string[] = [];
    if (report.gamesAdded > 0) parts.push(`${report.gamesAdded} added`);
    if (report.gamesRestored > 0) parts.push(`${report.gamesRestored} restored`);
    if (report.gamesSkipped > 0) parts.push(`${report.gamesSkipped} skipped`);
    if (report.errors.length > 0) parts.push(`${report.errors.length} error${report.errors.length !== 1 ? 's' : ''}`);
    const summary = parts.length > 0 ? parts.join(', ') : 'Nothing was pasted';
    if (report.errors.length > 0) {
      showError('Paste incomplete', `${summary}.`);
    } else {
      showSuccess('Paste complete', `${summary}.`);
    }
  };

  const handlePaste = async () => {
    let osText: string;
    try {
      osText = await readClipboardText();
    } catch {
      osText = '';
    }
    try {
      const result = await pasteFromClipboard(
        props.database.path,
        isPgn() ? 'pgn' : 'chess_browser',
        osText,
      );
      if (result.status === 'empty') {
        showError('Nothing to paste', 'Neither the system clipboard nor the app clipboard contains any PGN text.');
        return;
      }
      if (result.status === 'conflict') {
        const sources = result.sources!;
        setClipboardOsText(osText);
        setClipboardConflict({
          systemCount: sources.system.count,
          appCount: sources.app.count,
        });
        return;
      }
      if (result.report) {
        showIngestReport(result.report);
      }
    } catch (e) {
      showError('Paste failed', extractError(e).message);
    }
  };

  const handlePasteSource = async (source: ClipboardSource) => {
    setPastingClipboard(true);
    try {
      const path = props.database.path;
      const format = isPgn() ? 'pgn' : 'chess_browser';
      const report =
        source === 'system'
          ? await pasteGames(path, format, clipboardOsText())
          : source === 'app'
            ? await pasteGamesScratch(path, format)
            : await pasteGamesBoth(path, format, clipboardOsText());
      setClipboardConflict(null);
      showIngestReport(report);
    } catch (e) {
      showError('Paste failed', extractError(e).message);
      setClipboardConflict(null);
    } finally {
      setPastingClipboard(false);
    }
  };

  const handleCreate = () => {
    const dbPath = encodeURIComponent(props.database.path);
    const format = isPgn() ? '&format=pgn' : '';
    const url = `/index.html?db=${dbPath}&new=1${format}`;
    const label = `game-new-${hashString(props.database.path)}-${Date.now()}`;
    const size = loadGameWindowSize();
    import('@tauri-apps/api/webviewWindow').then(({ WebviewWindow }) => {
      new WebviewWindow(label, {
        url,
        title: 'New game',
        width: size?.width ?? 1000,
        height: size?.height ?? 700,
        center: true,
      });
    });
  };

  const columns = () => {
    const withDefaults = applyColumnDefaults(DEFAULT_COLUMNS, columnDefaults());
    return withDefaults.filter((c) => c.visible).map((c) => ({
      ...c,
      width: columnWidths()[c.key] ?? c.width,
    }));
  };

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
        <StatusMessage
          variant="warning"
          class="status-message--standalone"
          onDismiss={() => setPgnErrors([])}
          dismissLabel="Dismiss"
        >
          {pgnErrors().length} game{pgnErrors().length !== 1 ? 's' : ''} could not be parsed and {pgnErrors().length !== 1 ? 'are' : 'is'} not shown.
        </StatusMessage>
      </Show>
      <Show when={loadError()}>
        {(err) => (
          <StatusMessage
            variant="danger"
            class="status-message--standalone"
            title={err().code === 'incompatible_version' ? 'Incompatible database' : 'Failed to load games'}
            onDismiss={props.onClose}
            dismissLabel="Close"
          >
            {err().message}
          </StatusMessage>
        )}
      </Show>
      <Show when={!loadError()}>
        <div
          class="database-pane__tab-content"
          classList={{ 'database-pane__tab-content--active': activeTab() === 'games' }}
        >
          <GamesToolbar
            filterOpen={filterOpen()}
            filterActive={filterActive()}
            selectionCount={selection().size}
            restoreMode={selectedAllDeleted()}
            deleting={deleting()}
            onToggleFilter={handleToggleFilter}
            onClearFilter={handleClearFilter}
            onDelete={handleDelete}
            onCreateGame={handleCreate}
            onOpenGame={handleOpenSelectedGame}
            onCopy={handleCopy}
            onPaste={handlePaste}
            onAppendToScratch={handleAppendToScratch}
            showFilter={!isPgn()}
            showCreateGame={true}
            showDelete={true}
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
                onDeleteKey={handleDelete}
                onCopyKey={handleCopy}
                onPasteKey={handlePaste}
              />
            </Show>
            <Show when={deleteTarget()}>
              <ConfirmDeleteDialog
                count={deleteTarget()!.length}
                dbName={props.database.name}
                deleting={deleting()}
                onConfirm={handleConfirmDelete}
                onClose={() => setDeleteTarget(null)}
              />
            </Show>
            <Show when={clipboardConflict()}>
              <ClipboardSourceDialog
                systemCount={clipboardConflict()!.systemCount}
                appCount={clipboardConflict()!.appCount}
                pasting={pastingClipboard()}
                onSelect={handlePasteSource}
                onClose={() => setClipboardConflict(null)}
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
