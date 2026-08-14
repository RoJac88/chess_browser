import { createSignal, createEffect, onMount, onCleanup, Show } from 'solid-js';
import { Separator } from '@kobalte/core/separator';
import { StatusMessage } from './ui/StatusMessage';
import { ClipboardIcon, DirectoryIcon, DatabaseIcon, GearIcon } from './icons';
import { FsEntry, FavoriteEntry, OpenDatabase } from '../types';
import { listDirectory, getDefaultDirectory, getConfig, saveConfig, resolveFavorites, importPgnsWithProgress, createDatabase, createFolder, purgeDeletedGames, extractError, inspectGameTransfer, importGameTransfer, type GameTransferReport } from '../commands';
import { showError, showSuccess } from '../notify';
import type { IngestReport, ImportProgressDto } from '../commands';
import { parentPath, hashString, loadLastOpenedDir, saveLastOpenedDir } from '../utils';
import { toolbarIconSize } from '../uiPreferences';
import { AddressBar } from './AddressBar';
import { EntryList } from './EntryList';
import { FavoritesList } from './FavoritesList';
import { ImportDialog } from './ImportDialog';
import { PurgeDialog } from './PurgeDialog';
import { PropertiesDialog } from './PropertiesDialog';
import { NameInputDialog } from './NameInputDialog';
import { SettingsModal } from './SettingsModal';
import { useTauriEvent } from '../lib/composables';
import './FileExplorer.css';
import { readGameTransfer, setGameTransfer as setTransferPayload, type GameTransferPayload, type GameTransferDestination } from '../gameTransfer';
import { GameTransferDialog } from './GameTransferDialog';

const FALLBACK_PATH = '/';

interface FileExplorerProps {
  onDatabaseOpen?: (db: OpenDatabase) => void;
  activeDbPath?: string | null;
  onClipboardOpen?: () => void;
  activeClipboard?: boolean;
}

export function FileExplorer(props: FileExplorerProps) {
  const [currentPath, setCurrentPath] = createSignal(FALLBACK_PATH);
  const [entries, setEntries] = createSignal<FsEntry[]>([]);
  const [selectedIndex, setSelectedIndex] = createSignal<number | null>(null);
  const [error, setError] = createSignal<string | null>(null);
  const [favorites, setFavorites] = createSignal<FavoriteEntry[]>([]);
  const [favoritePaths, setFavoritePaths] = createSignal<string[]>([]);
  const [contextMenu, setContextMenu] = createSignal<{ x: number; y: number; entry: FsEntry } | null>(null);
  const [clipboardContextMenu, setClipboardContextMenu] = createSignal<{ x: number; y: number } | null>(null);
  const [propertiesEntry, setPropertiesEntry] = createSignal<FsEntry | null>(null);
  const [newDbOpen, setNewDbOpen] = createSignal(false);
  const [newFolderOpen, setNewFolderOpen] = createSignal(false);
  const [settingsOpen, setSettingsOpen] = createSignal(false);
  const [selectedDbPath, setSelectedDbPath] = createSignal<string | null>(null);
  const [selectedIndices, setSelectedIndices] = createSignal<Set<number>>(new Set());
  const [lastClickedIndex, setLastClickedIndex] = createSignal<number | null>(null);
  const [dragOverPath, setDragOverPath] = createSignal<string | null>(null);
  const [draggingPath, setDraggingPath] = createSignal<string | null>(null);
  const [importDialog, setImportDialog] = createSignal<{
    dbPath: string;
    dbName: string;
    pgnFiles: { path: string; name: string }[];
  } | null>(null);
  const [importDialogState, setImportDialogState] = createSignal<'confirm' | 'importing' | 'result'>('confirm');
  const [importResult, setImportResult] = createSignal<IngestReport[] | null>(null);
  const [importError, setImportError] = createSignal<string | null>(null);
  const [importProgress, setImportProgress] = createSignal<ImportProgressDto | null>(null);
  const [gameTransfer, setGameTransfer] = createSignal<{ transfer: GameTransferPayload; destination: GameTransferDestination; state: 'confirm' | 'importing' | 'result'; reports?: GameTransferReport[] | null; error?: string | null } | null>(null);
  const [purgeTarget, setPurgeTarget] = createSignal<{
    entry: FsEntry;
    state: 'confirm' | 'purging';
    error: string | null;
  } | null>(null);

  const loadDirectory = async (path: string) => {
    setSelectedIndex(null);
    setSelectedDbPath(null);
    setError(null);
    try {
      const result = await listDirectory(path);
      setEntries(result);
    } catch {
      setEntries([]);
      setError(`Could not list directory: ${path}`);
    }
  };

  onMount(async () => {
    try {
      const config = await getConfig();
      const paths = config.favorites || [];
      setFavoritePaths(paths);
      if (paths.length > 0) {
        const resolved = await resolveFavorites(paths);
        setFavorites(resolved);
      }
    } catch {
      // ignore config errors
    }

    try {
      const lastDir = loadLastOpenedDir();
      if (lastDir) {
        setCurrentPath(lastDir);
        await loadDirectory(lastDir);
        return;
      }
    } catch {
      // fall through to default
    }

    try {
      const home = await getDefaultDirectory();
      setCurrentPath(home);
      await loadDirectory(home);
    } catch {
      await loadDirectory(FALLBACK_PATH);
    }
  });

  const saveFavorites = async (paths: string[]) => {
    getConfig().then(cfg => {
      cfg.favorites = paths;
      saveConfig(cfg).catch(() => {});
    }).catch(() => {});
  };

  const loadFavorites = async () => {
    const paths = favoritePaths();
    if (paths.length > 0) {
      try {
        const resolved = await resolveFavorites(paths);
        setFavorites(resolved);
      } catch {
        setFavorites([]);
      }
    } else {
      setFavorites([]);
    }
  };

  const clearFavoriteStatus = (path: string) => {
    setFavorites((current) => current.map((entry) =>
      entry.path === path
        ? { ...entry, status: 'available', error: null }
        : entry,
    ));
  };

  const handleDatabaseOpenFailed = (payload: { path?: string; code?: string; message?: string }) => {
    if (!payload.path) return;
    const path = payload.path;
    const code = payload.code ?? 'error';
    const message = payload.message ?? 'The database could not be opened.';
    const status: FavoriteEntry['status'] = code === 'database_not_found'
      ? 'missing'
      : code === 'database_access_denied'
        ? 'access_denied'
        : 'invalid';

    if (code === 'database_not_found') {
      setEntries((current) => current.filter((entry) => entry.path !== path));
      if (selectedDbPath() === path && !favoritePaths().includes(path)) {
        setSelectedDbPath(null);
        setSelectedIndex(null);
      } else if (selectedDbPath() === path) {
        setSelectedIndex(null);
      }
    }
    setFavorites((current) => current.map((entry) =>
      entry.path === path ? { ...entry, status, error: message } : entry,
    ));
  };

  useTauriEvent<{ path?: string; code?: string; message?: string }>(
    'database-open-failed',
    handleDatabaseOpenFailed,
  );

  const navigateTo = async (path: string) => {
    setCurrentPath(path);
    await loadDirectory(path);
    saveLastOpenedDir(path);
    getConfig().then(cfg => {
      cfg.favorites = favoritePaths();
      saveConfig(cfg).catch(() => {});
    }).catch(() => {});
  };

  const handleNavigate = async (path: string) => {
    await navigateTo(path);
  };

  const handleUp = async () => {
    const parent = parentPath(currentPath());
    if (parent !== currentPath()) {
      await navigateTo(parent);
    }
  };

  const handleSelect = (index: number) => {
    setSelectedIndex(index);
    setLastClickedIndex(index);
  };

  const handleActivate = async (entry: FsEntry) => {
    if (entry.entry_type === 'database') {
      clearFavoriteStatus(entry.path);
      setSelectedDbPath(entry.path);
      const idx = entries().findIndex(e => e.path === entry.path);
      if (idx >= 0) setSelectedIndex(idx);
      props.onDatabaseOpen?.({ path: entry.path, name: entry.name, kind: 'chess_browser' });
    } else if (entry.entry_type === 'pgn_file') {
      setSelectedDbPath(entry.path);
      const idx = entries().findIndex(e => e.path === entry.path);
      if (idx >= 0) setSelectedIndex(idx);
      props.onDatabaseOpen?.({ path: entry.path, name: entry.name, kind: 'pgn' });
    } else if (entry.entry_type === 'directory') {
      await navigateTo(entry.path);
    }
  };

  const handleOpenClipboard = () => {
    const label = 'clipboard-db';
    const url = '/index.html?format=clipboard';
    import('@tauri-apps/api/webviewWindow').then(async ({ WebviewWindow }) => {
      const existing = await WebviewWindow.getByLabel(label);
      if (existing) {
        await existing.setFocus();
        return;
      }
      const win = new WebviewWindow(label, {
        url,
        title: 'Clipboard',
        width: 900,
        height: 600,
        center: true,
      });
      win.once('tauri://error', (e) => {
        console.error('Failed to open clipboard window:', e);
        showError('Failed to open window', 'The clipboard window could not be opened.');
      });
    }).catch((e) => {
      console.error('Failed to open clipboard window:', e);
      showError('Failed to open window', String(e));
    });
  };

  const handleOpenInWindow = (entry: FsEntry) => {
    if (entry.entry_type !== 'database' && entry.entry_type !== 'pgn_file') return;
    clearFavoriteStatus(entry.path);
    setSelectedDbPath(entry.path);
    const idx = entries().findIndex(e => e.path === entry.path);
    if (idx >= 0) setSelectedIndex(idx);

    const label = `db-${hashString(entry.path)}`;
    const format = entry.entry_type === 'pgn_file' ? '&format=pgn' : '';
    const url = `/index.html?db=${encodeURIComponent(entry.path)}${format}`;
    import('@tauri-apps/api/webviewWindow').then(async ({ WebviewWindow }) => {
      const existing = await WebviewWindow.getByLabel(label);
      if (existing) {
        await existing.setFocus();
        return;
      }
      const win = new WebviewWindow(label, {
        url,
        title: entry.name,
        width: 900,
        height: 600,
        center: true,
      });
      win.once('tauri://error', (e) => {
        console.error('Failed to open database window:', e);
        showError('Failed to open window', 'The database window could not be opened.');
      });
    }).catch((e) => {
      console.error('Failed to open database window:', e);
      showError('Failed to open window', String(e));
    });
  };

  const handleClearSelection = () => {
    setSelectedIndex(null);
    setSelectedIndices(new Set<number>());
    setLastClickedIndex(null);
  };

  const handleMultiSelect = (index: number) => {
    setSelectedIndices((prev) => {
      const next = new Set(prev);
      if (next.has(index)) next.delete(index);
      else next.add(index);
      return next;
    });
    setLastClickedIndex(index);
  };

  const handleRangeSelect = (index: number) => {
    const from = lastClickedIndex() ?? index;
    const to = index;
    const start = Math.min(from, to);
    const end = Math.max(from, to);
    const allSelectableIndices: number[] = [];
    for (let i = start; i <= end; i++) {
      const entry = entries()[i];
      if (entry && (entry.entry_type === 'database' || entry.entry_type === 'pgn_file')) {
        allSelectableIndices.push(i);
      }
    }
    setSelectedIndices(new Set(allSelectableIndices));
  };

  const handleWholeSourceDragStart = (entry: FsEntry, e: DragEvent) => {
    const selected = selectedIndices();
    const selectedEntries = [...selected]
      .map((index) => entries()[index])
      .filter((item): item is FsEntry =>
        item != null && (item.entry_type === 'database' || item.entry_type === 'pgn_file'));
    const entriesToDrag = selectedEntries.some((item) => item.path === entry.path)
      ? selectedEntries
      : [entry];
    if (entriesToDrag.length === 0) return;
    setTransferPayload(e, {
      version: 1,
      sources: entriesToDrag.map((item) => ({
        sourceKind: item.entry_type === 'pgn_file' ? 'pgn' : 'chess_browser',
        sourcePath: item.path,
        sourcePane: null,
        sourceIds: [],
        allGames: true,
        sourceName: item.name,
        count: 0,
      })),
    });
  };

  const handleSourceDragStart = (entry: FsEntry, e: DragEvent) => {
    setDraggingPath(entry.path);
    handleWholeSourceDragStart(entry, e);
  };

  const handleDragEnd = (entry: FsEntry, _e: DragEvent) => {
    if (draggingPath() === entry.path) setDraggingPath(null);
  };

  const handleDragEnter = (entry: FsEntry, _e: DragEvent) => {
    if (entry.entry_type === 'database') {
      setDragOverPath(entry.path);
    }
  };

  const handleDragLeave = (_entry: FsEntry, _e: DragEvent) => {
    setDragOverPath(null);
  };

  const handleDrop = async (entry: FsEntry, e: DragEvent) => {
    setDragOverPath(null);
    const gameSource = readGameTransfer(e);
    if (gameSource && entry.entry_type === 'database') {
      e.preventDefault();
      try {
        const inspected = await inspectGameTransfer(gameSource.sources.map((source) => ({
          sourceKind: source.sourceKind, sourcePath: source.sourcePath, sourcePane: source.sourcePane,
          sourceIds: source.sourceIds, allGames: source.allGames,
          sourceName: source.sourceName,
        })));
        const transfer = {
          ...gameSource,
          sources: gameSource.sources.map((source, index) => ({
            ...source, sourceIds: inspected[index].sourceIds, count: inspected[index].count,
          })),
        };
        setGameTransfer({
        transfer,
        destination: { kind: 'chess_browser', path: entry.path, pane: null, name: entry.name },
        state: 'confirm',
        reports: null,
        error: null,
        });
      } catch (error) {
        showError('Import unavailable', extractError(error).message);
      }
      return;
    }
    const raw = e.dataTransfer?.getData('application/json');
    if (!raw) return;
    let pgnPaths: string[];
    try { pgnPaths = JSON.parse(raw); } catch { return; }
    if (!Array.isArray(pgnPaths) || pgnPaths.length === 0) return;

    if (entry.entry_type === 'database') {
      setImportDialog({
        dbPath: entry.path,
        dbName: entry.name,
        pgnFiles: pgnPaths.map(p => ({ path: p, name: p.split('/').pop() || p })),
      });
      setImportDialogState('confirm');
      setImportResult(null);
      setImportError(null);
    } else if (entry.entry_type === 'pgn_file') {
      showError('Not supported', 'Importing a database into a PGN file is not supported.');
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
      setGameTransfer({ ...transfer, state: 'result', reports });
    } catch (e) {
      setGameTransfer({ ...transfer, state: 'result', error: extractError(e).message });
    }
  };

  const handleImportConfirm = async () => {
    const dlg = importDialog();
    if (!dlg) return;
    setImportDialogState('importing');
    setImportProgress(null);
    try {
      const result = await importPgnsWithProgress(
        dlg.dbPath,
        dlg.pgnFiles.map(f => f.path),
        (p) => setImportProgress(p),
      );
      setImportResult(result);
      setImportDialogState('result');
    } catch (e) {
      setImportError(extractError(e).message);
      setImportDialogState('result');
    }
  };

  const handleImportClose = () => {
    setImportDialog(null);
  };

  const handlePurge = async () => {
    const target = purgeTarget();
    if (!target) return;
    setPurgeTarget({ ...target, state: 'purging', error: null });
    try {
      const count = await purgeDeletedGames(target.entry.path);
      setPurgeTarget(null);
      if (count === 0) {
        showSuccess('Nothing to remove', `${target.entry.name} has no deleted games.`);
      } else {
        showSuccess(
          'Purge complete',
          `Removed ${count} deleted game${count !== 1 ? 's' : ''} from ${target.entry.name}.`,
        );
      }
    } catch (e) {
      const message = extractError(e).message;
      setPurgeTarget({ ...target, state: 'confirm', error: message });
      showError('Purge failed', message);
    }
  };

  const handleCreateDatabase = async (name: string) => {
    await createDatabase(currentPath(), name);
    setNewDbOpen(false);
    await loadDirectory(currentPath());
    const idx = entries().findIndex(e => e.name === name && e.entry_type === 'database');
    if (idx >= 0) setSelectedIndex(idx);
  };

  const handleCreateFolder = async (name: string) => {
    await createFolder(currentPath(), name);
    setNewFolderOpen(false);
    await loadDirectory(currentPath());
    const idx = entries().findIndex(e => e.name === name && e.entry_type === 'directory');
    if (idx >= 0) setSelectedIndex(idx);
  };

  const isMultiSelected = (index: number) => selectedIndices().has(index);

  const handleKeyDown = (e: KeyboardEvent) => {
    const current = selectedIndex();
    const items = entries();
    switch (e.key) {
      case 'ArrowDown':
        e.preventDefault();
        if (current === null) {
          setSelectedIndex(0);
        } else {
          setSelectedIndex(Math.min(current + 1, items.length - 1));
        }
        break;
      case 'ArrowUp':
        e.preventDefault();
        if (current === null) {
          setSelectedIndex(items.length - 1);
        } else {
          setSelectedIndex(Math.max(current - 1, 0));
        }
        break;
      case 'Enter':
        e.preventDefault();
        if (current !== null && items[current]) {
          handleActivate(items[current]);
        }
        break;
      case 'Escape':
        e.preventDefault();
        handleClearSelection();
        break;
    }
  };

  const isRoot = () => parentPath(currentPath()) === currentPath();

  const isFavorite = (path: string) => favoritePaths().includes(path);

  const getContextMenuEntries = (): FsEntry[] => {
    const menuEntry = contextMenu()?.entry;
    if (!menuEntry) return [];
    const multi = selectedIndices();
    if (multi.size > 0) {
      const selectedEntries: FsEntry[] = [];
      for (const idx of multi) {
        const entry = entries()[idx];
        if (entry && (entry.entry_type === 'database' || entry.entry_type === 'pgn_file')) {
          selectedEntries.push(entry);
        }
      }
      if (menuEntry.entry_type === 'database' || menuEntry.entry_type === 'pgn_file') {
        if (!selectedEntries.some(e => e.path === menuEntry.path)) {
          selectedEntries.push(menuEntry);
        }
      }
      return selectedEntries;
    }
    return [menuEntry];
  };

  const toggleFavoriteBatch = async (batch: FsEntry[]) => {
    closeContextMenu();
    if (batch.length === 0) return;
    const current = favoritePaths();
    const paths = batch.map(e => e.path);
    const favCount = paths.filter(p => current.includes(p)).length;
    const nonFavCount = paths.filter(p => !current.includes(p)).length;
    let updated: string[];
    if (favCount === 0) {
      updated = [...current, ...paths];
    } else if (nonFavCount === 0) {
      updated = current.filter(p => !paths.includes(p));
    } else {
      updated = [...current, ...paths.filter(p => !current.includes(p))];
    }
    setFavoritePaths(updated);
    await saveFavorites(updated);
    await loadFavorites();
  };

  const handleContextMenu = (entry: FsEntry, e: MouseEvent) => {
    e.preventDefault();
    setContextMenu({ x: e.clientX, y: e.clientY, entry });
  };

  const handleClipboardContextMenu = (e: MouseEvent) => {
    e.preventDefault();
    setClipboardContextMenu({ x: e.clientX, y: e.clientY });
  };

  const closeContextMenu = () => setContextMenu(null);
  const closeClipboardContextMenu = () => setClipboardContextMenu(null);

  createEffect(() => {
    if (props.activeDbPath == null) {
      setSelectedDbPath(null);
      setSelectedIndex(null);
      setLastClickedIndex(null);
    }
  });

  createEffect(() => {
    const menu = contextMenu();
    if (!menu) return;

    const clickHandler = (e: MouseEvent) => {
      const el = document.querySelector('.context-menu');
      if (el && !el.contains(e.target as Node)) {
        closeContextMenu();
      }
    };
    const keyHandler = (e: KeyboardEvent) => {
      if (e.key === 'Escape') closeContextMenu();
    };

    document.addEventListener('click', clickHandler);
    document.addEventListener('keydown', keyHandler);

    onCleanup(() => {
      document.removeEventListener('click', clickHandler);
      document.removeEventListener('keydown', keyHandler);
    });
  });

  createEffect(() => {
    const menu = clipboardContextMenu();
    if (!menu) return;

    const clickHandler = (e: MouseEvent) => {
      const el = document.querySelector('.clipboard-context-menu');
      if (el && !el.contains(e.target as Node)) {
        closeClipboardContextMenu();
      }
    };
    const keyHandler = (e: KeyboardEvent) => {
      if (e.key === 'Escape') closeClipboardContextMenu();
    };

    document.addEventListener('click', clickHandler);
    document.addEventListener('keydown', keyHandler);

    onCleanup(() => {
      document.removeEventListener('click', clickHandler);
      document.removeEventListener('keydown', keyHandler);
    });
  });

  return (
    <div class="file-explorer">
      <button
        type="button"
        class="file-explorer__clipboard"
        classList={{ 'file-explorer__clipboard--active': props.activeClipboard }}
        onClick={props.onClipboardOpen}
        onDblClick={handleOpenClipboard}
        onContextMenu={handleClipboardContextMenu}
        title="Open the clipboard database"
      >
        <span class="file-explorer__clipboard-icon"><ClipboardIcon size={toolbarIconSize(14)} /></span>
        <span class="file-explorer__clipboard-name">Clipboard</span>
      </button>
      <Show when={clipboardContextMenu()}>
        {(menu) => (
          <div
            class="context-menu clipboard-context-menu"
            style={{
              left: menu().x + 'px',
              top: menu().y + 'px',
            }}
          >
            <button
              type="button"
              class="context-menu__item"
              onClick={() => {
                closeClipboardContextMenu();
                handleOpenClipboard();
              }}
            >
              Open in new window
            </button>
          </div>
        )}
      </Show>
      <Separator class="file-explorer__separator" />
      <FavoritesList
        favorites={favorites()}
        selectedPath={selectedDbPath()}
        dragOverPath={dragOverPath()}
        onActivate={handleActivate}
        onOpenInWindow={handleOpenInWindow}
        onContextMenu={handleContextMenu}
        onDragOver={handleDragEnter}
        onDragEnter={handleDragEnter}
        onDragLeave={handleDragLeave}
        onDrop={handleDrop}
        onDragStart={handleSourceDragStart}
        onDragEnd={handleDragEnd}
        draggingPath={draggingPath()}
      />
      <Separator class="file-explorer__separator" />
      <AddressBar
        path={currentPath()}
        error={error()}
        onNavigate={handleNavigate}
        onUp={handleUp}
        upDisabled={isRoot()}
      />
      <Separator class="file-explorer__separator" />
      <Show when={error()}>
        <StatusMessage variant="danger" class="file-explorer__error">{error()}</StatusMessage>
      </Show>
      <EntryList
        entries={entries()}
        selectedIndex={selectedIndex()}
        onSelect={handleSelect}
        onActivate={handleActivate}
        onOpenInWindow={handleOpenInWindow}
        onClearSelection={handleClearSelection}
        onKeyDown={handleKeyDown}
        onContextMenu={handleContextMenu}
        onMultiSelect={handleMultiSelect}
        onRangeSelect={handleRangeSelect}
        multiSelected={isMultiSelected}
        onDragStart={handleSourceDragStart}
        onDragEnd={handleDragEnd}
        onDragOver={handleDragEnter}
        onDragEnter={handleDragEnter}
        onDragLeave={handleDragLeave}
        onDrop={handleDrop}
        dragOverPath={dragOverPath()}
        draggingPath={draggingPath()}
      />
      <Show when={contextMenu()}>
        {(menu) => (
          <div
            class="context-menu"
            style={{
              left: menu().x + 'px',
              top: menu().y + 'px',
            }}
          >
            <Show when={menu().entry.entry_type === 'database' || menu().entry.entry_type === 'pgn_file'}>
              <button
                class="context-menu__item"
                onClick={() => {
                  const entry = menu().entry;
                  closeContextMenu();
                  handleOpenInWindow(entry);
                }}
              >
                Open in new window
              </button>
            </Show>
            <Show when={menu().entry.entry_type === 'database'}>
              <button
                class="context-menu__item"
                onClick={() => {
                  const entry = menu().entry;
                  closeContextMenu();
                  setPurgeTarget({ entry, state: 'confirm', error: null });
                }}
              >
                Remove deleted games
              </button>
            </Show>
            <button
              class="context-menu__item"
              onClick={() => toggleFavoriteBatch(getContextMenuEntries())}
            >
              {(() => {
                const entries = getContextMenuEntries();
                if (entries.length <= 1) {
                  return isFavorite(entries[0]?.path) ? 'Remove from favorites' : 'Add to favorites';
                }
                const favCount = entries.filter(e => isFavorite(e.path)).length;
                const nonFavCount = entries.length - favCount;
                if (favCount === 0) return `Add to favorites (${entries.length})`;
                if (nonFavCount === 0) return `Remove from favorites (${entries.length})`;
                return `Add to favorites (${nonFavCount})`;
              })()}
            </button>
            <button
              class="context-menu__item"
              onClick={() => {
                const entry = menu().entry;
                closeContextMenu();
                setPropertiesEntry(entry);
              }}
            >
              Properties
            </button>
          </div>
        )}
      </Show>
      <Show when={importDialog()}>
        {(dlg) => (
          <ImportDialog
            dbName={dlg().dbName}
            pgnFiles={dlg().pgnFiles}
            state={importDialogState()}
            result={importResult() ?? undefined}
            error={importError() ?? undefined}
            progress={importProgress() ?? undefined}
            onConfirm={handleImportConfirm}
            onClose={handleImportClose}
          />
        )}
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
      <Show when={propertiesEntry()}>
        {(entry) => (
          <PropertiesDialog
            path={entry().path}
            onClose={() => setPropertiesEntry(null)}
          />
        )}
      </Show>
      <Show when={purgeTarget()}>
        {(target) => (
          <PurgeDialog
            dbName={target().entry.name}
            state={target().state}
            error={target().error}
            onConfirm={handlePurge}
            onClose={() => setPurgeTarget(null)}
          />
        )}
      </Show>
      <div class="file-explorer__toolbar">
        <div class="file-explorer__toolbar-section">
          <button
            type="button"
            class="file-explorer__toolbar-button"
            title="New database"
            onClick={() => setNewDbOpen(true)}
          >
            <DatabaseIcon size={toolbarIconSize(16)} />
          </button>
          <button
            type="button"
            class="file-explorer__toolbar-button"
            title="New folder"
            onClick={() => setNewFolderOpen(true)}
          >
            <DirectoryIcon size={toolbarIconSize(16)} />
          </button>
        </div>
        <div class="file-explorer__toolbar-section">
          <button
            type="button"
            class="file-explorer__toolbar-button"
            title="Settings"
            onClick={() => setSettingsOpen(true)}
          >
            <GearIcon size={toolbarIconSize(16)} />
          </button>
        </div>
      </div>
      <Show when={newDbOpen()}>
        <NameInputDialog
          title="New database"
          submitLabel="Create"
          submittingLabel="Creating..."
          placeholder="database name"
          path={currentPath()}
          onCreate={handleCreateDatabase}
          onClose={() => setNewDbOpen(false)}
        />
      </Show>
      <Show when={newFolderOpen()}>
        <NameInputDialog
          title="New folder"
          submitLabel="Create"
          submittingLabel="Creating..."
          placeholder="folder name"
          path={currentPath()}
          onCreate={handleCreateFolder}
          onClose={() => setNewFolderOpen(false)}
        />
      </Show>
      <Show when={settingsOpen()}>
        <SettingsModal
          onClose={() => setSettingsOpen(false)}
        />
      </Show>
    </div>
  );
}
