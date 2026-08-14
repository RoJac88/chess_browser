import { createSignal, createMemo, createEffect, onMount, onCleanup, Show } from 'solid-js';
import { Button } from '@kobalte/core/button';
import type { ClipboardDb, ClipboardPaneKind, GameRecord, ClipboardSource } from '../../types';
import { DEFAULT_COLUMNS, CLIPBOARD_PANE_LABELS } from '../../types';
import { clipboardList, clipboardMoveGames, clipboardDeleteGames, readClipboardText, extractError, clearScratchpad, importGameTransfer, inspectGameTransfer, type GameTransferReport } from '../../commands';
import type { CommandError } from '../../commands';
import { showError, showSuccess } from '../../notify';
import { TabsBar } from '../ui/TabsBar';
import { GamesTable } from '../DatabasePane/GamesTable';
import { ConfirmDeleteDialog } from '../DatabasePane/ConfirmDeleteDialog';
import { ConfirmClearDialog } from './ConfirmClearDialog';
import { StatusBar } from '../ui/StatusBar';
import { StatusMessage } from '../ui/StatusMessage';
import { MoveIcon, NewGameIcon, OpenGameIcon, DeleteIcon, EraserIcon } from '../icons';
import { applyColumnDefaults, loadClipboardPane, saveClipboardPane, sortGames } from '../../utils';
import { useColumnDefaults, useColumnWidths, usePersistedSort, useSelectionState, useTauriEvent } from '../../lib/composables';
import { openGameWindow } from '../../webview';
import { toolbarIconSize } from '../../uiPreferences';
import './ClipboardPane.css';
import { readGameTransfer, type GameTransferPayload, type GameTransferDestination } from '../../gameTransfer';
import { GameTransferDialog } from '../GameTransferDialog';

export function ClipboardPane() {
  const [db, setDb] = createSignal<ClipboardDb | null>(null);
  const savedPane = loadClipboardPane();
  const [activePane, setActivePane] = createSignal<ClipboardPaneKind>(
    savedPane === 'system' || savedPane === 'scratch' ? savedPane : 'system'
  );
  const [loading, setLoading] = createSignal(true);
  const [loadError, setLoadError] = createSignal<CommandError | null>(null);
  const { selection, lastClickedIndex, handleSelectionChange, clearSelection } = useSelectionState();
  const { sortState, handleSortChange } = usePersistedSort();
  const { columnWidths, handleColumnResize } = useColumnWidths();
  const { columnDefaults } = useColumnDefaults();
  const [deleteTarget, setDeleteTarget] = createSignal<number[] | null>(null);
  const [deleting, setDeleting] = createSignal(false);
  const [clearTarget, setClearTarget] = createSignal(false);
  const [clearing, setClearing] = createSignal(false);
  const [moving, setMoving] = createSignal(false);
  const [gameTransfer, setGameTransfer] = createSignal<{ transfer: GameTransferPayload; destination: GameTransferDestination; state: 'confirm' | 'importing' | 'result'; reports?: GameTransferReport[] | null; error?: string | null } | null>(null);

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

  useTauriEvent('clipboard-changed', () => void refresh());

  useTauriEvent('games-changed', () => void refresh());

  onMount(() => {
    void refresh();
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

  const sortedIds = createMemo(() => sortGames(allGames(), sortState()).map((g) => g.id));

  const selectedCount = () => selection().size;

  const handlePaneChange = (pane: string) => {
    setActivePane(pane as ClipboardPaneKind);
    clearSelection();
    setDeleteTarget(null);
  };

  createEffect(() => {
    saveClipboardPane(activePane());
  });

  const handleActivate = (id: number) => {
    const pane = activePane();
    const url = `/index.html?format=clipboard&pane=${pane}&game=${id}`;
    const label = `game-clipboard-${pane}-${id}`;
    openGameWindow(label, url, `Game #${id}`);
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
    openGameWindow(label, url, 'New game');
  };

  const transferSource = (): GameTransferPayload => ({
    version: 1,
    sources: [{ sourceKind: 'clipboard', sourcePath: '', sourcePane: activePane(),
      sourceIds: [...selection()], allGames: false, sourceName: CLIPBOARD_PANE_LABELS[activePane()], count: selection().size }],
  });

  const handleGameDrop = async (e: DragEvent) => {
    const source = readGameTransfer(e);
    if (!source || source.sources.some((s) => s.sourceKind === 'clipboard' && s.sourcePane === activePane())) return;
    e.preventDefault();
    try {
      const inspected = await inspectGameTransfer(source.sources.map((item) => ({
        sourceKind: item.sourceKind, sourcePath: item.sourcePath, sourcePane: item.sourcePane,
        sourceIds: item.sourceIds, allGames: item.allGames, sourceName: item.sourceName,
      })));
      const transfer = { ...source, sources: source.sources.map((item, index) => ({
        ...item, sourceIds: inspected[index].sourceIds, count: inspected[index].count,
      })) };
      setGameTransfer({
        transfer,
        destination: { kind: 'clipboard', path: '', pane: activePane(), name: CLIPBOARD_PANE_LABELS[activePane()] },
        state: 'confirm', reports: null, error: null,
      });
    } catch (error) {
      showError('Import unavailable', extractError(error).message);
    }
  };

  const confirmGameTransfer = async () => {
    const transfer = gameTransfer();
    if (!transfer) return;
    setGameTransfer({ ...transfer, state: 'importing', error: null });
    try {
      const reports = await importGameTransfer(
        transfer.transfer.sources.map((source) => ({
          sourceKind: source.sourceKind, sourcePath: source.sourcePath, sourcePane: source.sourcePane,
          sourceIds: source.sourceIds, allGames: source.allGames,
          sourceName: source.sourceName,
        })),
        transfer.destination.kind,
        transfer.destination.path,
        transfer.destination.pane,
      );
      await refresh();
      setGameTransfer({ ...transfer, state: 'result', reports });
    } catch (e) {
      setGameTransfer({ ...transfer, state: 'result', error: extractError(e).message });
    }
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
          `${result.moved} game${result.moved !== 1 ? 's' : ''} moved to ${CLIPBOARD_PANE_LABELS[target]}.`,
        );
      }
      clearSelection();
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
      clearSelection();
      showSuccess('Deleted', `${count} game${count !== 1 ? 's' : ''} removed from ${CLIPBOARD_PANE_LABELS[pane]}.`);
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
      clearSelection();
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
        tabs={(['system', 'scratch'] as const).map((id) => ({ id, label: CLIPBOARD_PANE_LABELS[id] }))}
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
               transfer={transferSource()}
               onDragOver={(e) => { e.preventDefault(); e.dataTransfer!.dropEffect = 'copy'; }}
               onDrop={handleGameDrop}
             />
           </Show>
           <Show when={gameTransfer()}>
             {(transfer) => (
               <GameTransferDialog
                 transfer={transfer().transfer}
                 destination={transfer().destination}
                 state={transfer().state}
                 reports={transfer().reports}
                 error={transfer().error}
                 onConfirm={confirmGameTransfer}
                 onClose={() => setGameTransfer(null)}
               />
             )}
           </Show>
          <Show when={deleteTarget()}>
            <ConfirmDeleteDialog
              count={deleteTarget()!.length}
              dbName={CLIPBOARD_PANE_LABELS[activePane()]}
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
