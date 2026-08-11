import { createSignal, onMount, Show } from 'solid-js';
import { Region as ToastRegion, List as ToastList } from '@kobalte/core/toast';
import type { DbKind, OpenDatabase } from './types';
import { getConfig, saveConfig } from './commands';
import { FileExplorer } from './components/FileExplorer';
import { DatabasePane } from './components/DatabasePane/DatabasePane';
import { DatabaseHeader } from './components/DatabasePane/DatabaseHeader';
import { GameViewer } from './components/GameViewer/GameViewer';
import { ChessIcon } from './components/icons';
import './App.css';
import './toasts.css';

const DEFAULT_SIDEBAR_WIDTH = 260;
const MIN_SIDEBAR_WIDTH = 180;
const MAX_SIDEBAR_WIDTH = 500;

function getFormat(): DbKind {
  const format = new URLSearchParams(window.location.search).get('format');
  return format === 'pgn' ? 'pgn' : 'chess_browser';
}

function getGameViewerParams(): { dbPath: string; gameId: number; format: DbKind } | null {
  const params = new URLSearchParams(window.location.search);
  const dbPath = params.get('db');
  const gameId = params.get('game');
  if (dbPath && gameId) {
    return { dbPath, gameId: parseInt(gameId, 10), format: getFormat() };
  }
  return null;
}

function getNewGameViewerParams(): { dbPath: string; format: DbKind } | null {
  const params = new URLSearchParams(window.location.search);
  const dbPath = params.get('db');
  if (dbPath && params.get('new') === '1') {
    return { dbPath, format: getFormat() };
  }
  return null;
}

function getDatabaseWindowParams(): { dbPath: string; dbName: string; kind: DbKind } | null {
  const params = new URLSearchParams(window.location.search);
  const dbPath = params.get('db');
  if (dbPath && !params.get('game')) {
    const dbName = dbPath.split(/[\\/]/).pop() ?? dbPath;
    return { dbPath, dbName, kind: getFormat() };
  }
  return null;
}

function closeCurrentWindow() {
  import('@tauri-apps/api/webviewWindow').then(({ getCurrentWebviewWindow }) => {
    getCurrentWebviewWindow().close();
  }).catch(() => {});
}

export function App() {
  const [newGameParams] = createSignal(getNewGameViewerParams());
  const [gameViewerParams] = createSignal(getGameViewerParams());
  const [dbWindowParams] = createSignal(getDatabaseWindowParams());

  if (newGameParams()) {
    const params = newGameParams()!;
    return (
      <>
        <GameViewer dbPath={params.dbPath} format={params.format} mode="new" />
        <ToastRegion class="toast-region">
          <ToastList class="toast-list" />
        </ToastRegion>
      </>
    );
  }

  if (gameViewerParams()) {
    const params = gameViewerParams()!;
    return (
      <>
        <GameViewer dbPath={params.dbPath} gameId={params.gameId} format={params.format} />
        <ToastRegion class="toast-region">
          <ToastList class="toast-list" />
        </ToastRegion>
      </>
    );
  }

  if (dbWindowParams()) {
    const params = dbWindowParams()!;
    onMount(async () => {
      document.title = params.dbName;
      try {
        const { getCurrentWebviewWindow } = await import('@tauri-apps/api/webviewWindow');
        await getCurrentWebviewWindow().setTitle(params.dbName);
      } catch {
        // Window title updates are best-effort
      }
    });
    return (
      <>
        <DatabasePane
          database={{ path: params.dbPath, name: params.dbName, kind: params.kind }}
          onClose={closeCurrentWindow}
        />
        <ToastRegion class="toast-region">
          <ToastList class="toast-list" />
        </ToastRegion>
      </>
    );
  }

  const [openDatabase, setOpenDatabase] = createSignal<OpenDatabase | null>(null);
  const [sidebarWidth, setSidebarWidth] = createSignal(DEFAULT_SIDEBAR_WIDTH);

  onMount(async () => {
    try {
      const config = await getConfig();
      if (config.sidebarWidth) {
        setSidebarWidth(config.sidebarWidth);
      }
    } catch {
      // use default
    }
  });

  const handleDatabaseOpen = (db: OpenDatabase) => {
    setOpenDatabase((prev) => (prev && prev.path === db.path ? prev : db));
  };

  const handleCloseDatabase = () => {
    setOpenDatabase(null);
  };

  const handleDividerMouseDown = (e: MouseEvent) => {
    e.preventDefault();
    const startX = e.clientX;
    const startWidth = sidebarWidth();

    const onMouseMove = (e: MouseEvent) => {
      const newWidth = Math.max(MIN_SIDEBAR_WIDTH, Math.min(MAX_SIDEBAR_WIDTH, startWidth + e.clientX - startX));
      setSidebarWidth(newWidth);
    };

    const onMouseUp = () => {
      document.removeEventListener('mousemove', onMouseMove);
      document.removeEventListener('mouseup', onMouseUp);
      getConfig().then(cfg => {
        cfg.sidebarWidth = sidebarWidth();
        saveConfig(cfg);
      }).catch(() => {});
    };

    document.addEventListener('mousemove', onMouseMove);
    document.addEventListener('mouseup', onMouseUp);
  };

  return (
    <div class="app-layout">
      <div class="app-layout__sidebar" style={{ width: sidebarWidth() + 'px' }}>
        <FileExplorer onDatabaseOpen={handleDatabaseOpen} activeDbPath={openDatabase()?.path ?? null} />
      </div>
      <div class="app-layout__divider" onMouseDown={handleDividerMouseDown} />
      <main class="app-layout__main">
        <Show when={openDatabase()} keyed fallback={
          <div class="app-layout__welcome">
            <span class="app-layout__welcome-icon"><ChessIcon size={48} /></span>
            <p>Open a chess database to browse games</p>
          </div>
        }>
        {(db) => (
          <>
            <DatabaseHeader name={db.name} />
            <DatabasePane database={db} onClose={handleCloseDatabase} />
          </>
        )}
        </Show>
      </main>
      <ToastRegion class="toast-region">
        <ToastList class="toast-list" />
      </ToastRegion>
    </div>
  );
}
