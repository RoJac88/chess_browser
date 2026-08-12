import { createSignal, createMemo, createEffect, onMount, onCleanup, Show } from 'solid-js';
import { listen } from '@tauri-apps/api/event';
import { Button } from '@kobalte/core/button';
import type { ClipboardDb, ClipboardPane, GameRecord, SortState, ClipboardSource } from '../../types';
import { DEFAULT_COLUMNS } from '../../types';
import { clipboardList, clipboardMoveGames, clipboardDeleteGames, readClipboardText, extractError, clearScratchpad, getConfig } from '../../commands';
import type { CommandError } from '../../commands';
import { showError, showSuccess } from '../../notify';
import { TabsBar } from '../ui/TabsBar';
import { GamesTable } from '../DatabasePane/GamesTable';
import { ConfirmDeleteDialog } from '../DatabasePane/ConfirmDeleteDialog';
import { ConfirmClearDialog } from './ConfirmClearDialog';
import { StatusBar } from '../DatabasePane/StatusBar';
import { StatusMessage } from '../ui/StatusMessage';
import { MoveIcon, NewGameIcon, OpenGameIcon, DeleteIcon, EraserIcon } from '../icons';
import { loadColumnWidths, saveColumnWidths, applyColumnDefaults, loadDefaultSortColumn, saveDefaultSortColumn, loadDefaultSortDirection, saveDefaultSortDirection, loadGameWindowSize, loadClipboardPane, saveClipboardPane } from '../../utils';
import { toolbarIconSize } from '../../uiPreferences';
import './ClipboardPane.css';

const PANE_LABELS: Record<ClipboardPane, string> = {
  system: 'System clipboard',
  scratch: 'App scratch',
};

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

export function ClipboardPane() {
  const [db, setDb] = createSignal<ClipboardDb | null>(null);
  const savedPane = loadClipboardPane();
  const [activePane, setActivePane] = createSignal<ClipboardPane>(
    savedPane === 'system' || savedPane === 'scratch' ? savedPane : 'system'
  );
  const [loading, setLoading] = createSignal(true);
  const [loadError, setLoadError] = createSignal<CommandError | null>(null);
  const [selection, setSelection] = createSignal<Set<number>>(new Set());
  const [lastClickedIndex, setLastClickedIndex] = createSignal<number | null>(null);
  const savedSortCol = loadDefaultSortColumn() as keyof GameRecord | null;
  const savedSortDir = loadDefaultSortDirection();
  const [sortState, setSortState] = createSignal<SortState>({
    column: savedSortCol && ['id', 'white', 'black', 'white_elo', 'black_elo', 'event', 'date', 'result', 'moves', 'site', 'round'].includes(savedSortCol) ? savedSortCol : 'date',
    direction: savedSortDir ?? 'desc',
  });
  const [columnWidths, setColumnWidths] = createSignal<Record<string, number>>(loadColumnWidths());
  const [columnDefaults, setColumnDefaults] = createSignal<{ key: string; visible?: boolean; width?: number }[]>([]);
  const [deleteTarget, setDeleteTarget] = createSignal<number[] | null>(null);
  const [deleting, setDeleting] = createSignal(false);
  const [clearTarget, setClearTarget] = createSignal(false);
  const [clearing, setClearing] = createSignal(false);
  const [moving, setMoving] = createSignal(false);

  let refreshGen = 0;
  let lastSystemText = '';

  async function refresh() {
    const gen = ++refreshGen;
    try {
      const data = await clipboardList();
      if (gen !== refreshGen) return;
      setDb(data);
      setLoadError(null);
      if (activePane() === 'system') {
        try {
          lastSystemText = await readClipboardText();
        } catch {
          // ignore
        }
      }
    } catch (e) {
      if (gen === refreshGen) setLoadError(extractError(e));
    } finally {
      if (gen === refreshGen) setLoading(false);
    }
  }

  async function checkSystemClipboard() {
    if (activePane() !== 'system') return;
    try {
      const text = await readClipboardText();
      if (text !== lastSystemText) {
        lastSystemText = text;
        await refresh();
      }
    } catch {
      // ignore
    }
  }

  onMount(() => {
    void refresh();
    getConfig().then(config => {
      if (config.columns) {
        setColumnDefaults(config.columns);
      }
    }).catch(() => {});
  });

  createEffect(() => {
    let unlisten: (() => void) | undefined;
    listen('clipboard-changed', () => {
      void refresh();
    }).then((fn) => {
      unlisten = fn;
    });
    onCleanup(() => unlisten?.());
  });

  createEffect(() => {
    let unlisten: (() => void) | undefined;
    listen('games-changed', () => {
      void refresh();
    }).then((fn) => {
      unlisten = fn;
    });
    onCleanup(() => unlisten?.());
  });

  createEffect(() => {
    const handleFocus = () => void checkSystemClipboard();
    window.addEventListener('focus', handleFocus);
    document.addEventListener('visibilitychange', handleFocus);

    onCleanup(() => {
      window.removeEventListener('focus', handleFocus);
      document.removeEventListener('visibilitychange', handleFocus);
    });
  });

  createEffect(() => {
    if (activePane() === 'system') {
      void checkSystemClipboard();
    }
  });

  const source = createMemo<ClipboardSource | null>(() => db()?.[activePane()] ?? null);
  const allGames = createMemo<GameRecord[]>(() => source()?.games ?? []);
  const parseErrors = createMemo(() => source()?.errors ?? []);

  const sortedIds = createMemo(() => applySort(allGames(), sortState()).map((g) => g.id));

  const selectedCount = () => selection().size;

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

  const handleSelectionChange = (keys: Set<number>, lastClicked: number | null) => {
    setSelection(keys);
    setLastClickedIndex(lastClicked);
  };

  const handlePaneChange = (pane: string) => {
    setActivePane(pane as ClipboardPane);
    setSelection(new Set<number>());
    setLastClickedIndex(null);
    setDeleteTarget(null);
  };

  createEffect(() => {
    saveClipboardPane(activePane());
  });

  const handleActivate = (id: number) => {
    const pane = activePane();
    const url = `/index.html?format=clipboard&pane=${pane}&game=${id}`;
    const label = `game-clipboard-${pane}-${id}`;
    const size = loadGameWindowSize();
    import('@tauri-apps/api/webviewWindow').then(({ WebviewWindow }) => {
      new WebviewWindow(label, {
        url,
        title: `Game #${id}`,
        width: size?.width ?? 1000,
        height: size?.height ?? 700,
        center: true,
      });
    });
  };

  const handleOpenSelected = () => {
    const first = selection().values().next().value;
    if (first === undefined) return;
    handleActivate(first);
  };

  const handleNewGame = () => {
    const pane = activePane();
    const url = `/index.html?format=clipboard&pane=${pane}&new=1`;
    const label = `game-new-clipboard-${pane}-${Date.now()}`;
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

  const handleMove = async () => {
    const pane = activePane();
    const ids = [...selection()];
    if (ids.length === 0 || moving()) return;
    const target = pane === 'system' ? 'scratch' : 'system';
    setMoving(true);
    try {
      const result = await clipboardMoveGames(pane, ids);
      if (result.writeBackFailed) {
        showError(
          'Move incomplete',
          pane === 'system'
            ? `${result.moved} game${result.moved !== 1 ? 's' : ''} copied to the app scratch, but the system clipboard could not be rewritten. Nothing was lost.`
            : `${result.moved} game${result.moved !== 1 ? 's' : ''} could not be moved to the system clipboard, so they were left in the app scratch.`,
        );
      } else {
        showSuccess(
          'Move',
          `${result.moved} game${result.moved !== 1 ? 's' : ''} moved to ${PANE_LABELS[target]}.`,
        );
      }
      setSelection(new Set<number>());
      setDeleteTarget(null);
      await refresh();
    } catch (e) {
      showError('Move failed', extractError(e).message);
    } finally {
      setMoving(false);
    }
  };

  const handleDelete = () => {
    const pane = activePane();
    const games = allGames();
    const ids = games
      .filter((g) => selection().has(g.id))
      .map((g) => g.id);
    if (ids.length === 0) return;

    if (pane === 'scratch' && ids.length === games.length) {
      setClearTarget(true);
      return;
    }

    setDeleteTarget(ids);
  };

  const handleConfirmDelete = async () => {
    const pane = activePane();
    const ids = deleteTarget();
    if (!ids || ids.length === 0 || deleting()) return;
    setDeleting(true);
    try {
      const count = await clipboardDeleteGames(pane, ids);
      setDeleteTarget(null);
      setSelection(new Set<number>());
      showSuccess('Deleted', `${count} game${count !== 1 ? 's' : ''} removed from ${PANE_LABELS[pane]}.`);
      await refresh();
    } catch (e) {
      showError('Delete failed', extractError(e).message);
      setDeleteTarget(null);
      await refresh();
    } finally {
      setDeleting(false);
    }
  };

  const handleClear = () => {
    if (activePane() !== 'scratch' || allGames().length === 0) return;
    setClearTarget(true);
  };

  const handleConfirmClear = async () => {
    if (!clearTarget() || clearing()) return;
    setClearing(true);
    try {
      await clearScratchpad();
      setClearTarget(false);
      setSelection(new Set<number>());
      showSuccess('Cleared', 'The app scratch has been cleared.');
      await refresh();
    } catch (e) {
      showError('Clear failed', extractError(e).message);
      setClearTarget(false);
      await refresh();
    } finally {
      setClearing(false);
    }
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

  const statusText = () => {
    const s = source();
    if (!s || loading()) return null;
    switch (s.status) {
      case 'empty':
        return 'The clipboard is empty. Copy PGN text anywhere, or create a new game.';
      case 'no_games':
        return 'The clipboard contains text but no PGN games were found.';
      case 'parse_error':
        return `${parseErrors().length} game${parseErrors().length !== 1 ? 's' : ''} could not be parsed and ${parseErrors().length !== 1 ? 'are' : 'is'} not shown.`;
      default:
        return null;
    }
  };

  return (
    <div class="clipboard-pane">
      <TabsBar
        value={activePane()}
        onChange={handlePaneChange}
        tabs={[
          { id: 'system', label: 'System clipboard' },
          { id: 'scratch', label: 'App scratch' },
        ]}
      />
      <div class="clipboard-pane__toolbar">
        <Button
          class="clipboard-pane__button"
          disabled={selectedCount() === 0}
          onClick={handleOpenSelected}
          title="Open selected game"
          aria-label="Open selected game"
        >
          <OpenGameIcon size={toolbarIconSize(20)} />
        </Button>
        <Button
          class="clipboard-pane__button"
          onClick={handleNewGame}
          title="New game"
          aria-label="New game"
        >
          <NewGameIcon size={toolbarIconSize(20)} />
        </Button>
        <div class="clipboard-pane__toolbar-spacer" />
        <Button
          class="clipboard-pane__button clipboard-pane__button--move"
          disabled={selectedCount() === 0 || moving()}
          onClick={handleMove}
          title={`Move selected games to the ${activePane() === 'system' ? 'app scratch' : 'system clipboard'}`}
          aria-label="Move selected games to the other clipboard"
        >
          <MoveIcon size={toolbarIconSize(20)} />
          <span class="clipboard-pane__move-label">
            Move to {activePane() === 'system' ? 'app scratch' : 'system clipboard'}
          </span>
        </Button>
        <div class="clipboard-pane__toolbar-spacer" />
        <Show when={activePane() === 'scratch'}>
          <Button
            class="clipboard-pane__button clipboard-pane__button--clear"
            disabled={allGames().length === 0 || clearing()}
            onClick={handleClear}
            title="Clear app scratch"
            aria-label="Clear app scratch"
          >
            <EraserIcon size={toolbarIconSize(20)} />
          </Button>
        </Show>
        <Button
          class="clipboard-pane__button clipboard-pane__button--delete"
          disabled={selectedCount() === 0 || deleting()}
          onClick={handleDelete}
          title="Delete selected games"
          aria-label="Delete selected games"
        >
          <DeleteIcon size={toolbarIconSize(20)} />
        </Button>
      </div>
      <Show when={loadError()}>
        {(err) => (
          <StatusMessage variant="danger" class="status-message--standalone" title="Failed to load the clipboard">
            {err().message}
          </StatusMessage>
        )}
      </Show>
      <Show when={!loadError()}>
        <Show when={statusText()}>
          <StatusMessage variant={parseErrors().length > 0 ? 'warning' : 'info'} class="status-message--standalone">
            {statusText()}
          </StatusMessage>
        </Show>
        <div class="clipboard-pane__table-area">
          <Show when={loading()}>
            <div class="clipboard-pane__loading">
              <span class="clipboard-pane__loading-spinner" aria-hidden="true" />
              Loading clipboard...
            </div>
          </Show>
          <Show when={!loading()}>
            <GamesTable
              allGames={allGames()}
              displayIds={sortedIds()}
              selection={selection()}
              columns={columns()}
              sortState={sortState()}
              lastClickedIndex={lastClickedIndex()}
              onSortChange={handleSortChange}
              onSelectionChange={handleSelectionChange}
              onColumnResize={handleColumnResize}
              onActivate={handleActivate}
              onDeleteKey={handleDelete}
              onCopyKey={() => {}}
              onPasteKey={() => {}}
            />
          </Show>
          <Show when={deleteTarget()}>
            <ConfirmDeleteDialog
              count={deleteTarget()!.length}
              dbName={PANE_LABELS[activePane()]}
              deleting={deleting()}
              onConfirm={handleConfirmDelete}
              onClose={() => setDeleteTarget(null)}
            />
          </Show>
          <Show when={clearTarget()}>
            <ConfirmClearDialog
              deleting={clearing()}
              onConfirm={handleConfirmClear}
              onClose={() => setClearTarget(false)}
            />
          </Show>
        </div>
        <StatusBar
          totalCount={allGames().length}
          filteredCount={allGames().length}
          selectedCount={selectedCount()}
          filterActive={false}
          loading={loading()}
        />
      </Show>
    </div>
  );
}
