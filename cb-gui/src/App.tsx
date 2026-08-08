import { createSignal, onMount, Show } from 'solid-js';
import { Region as ToastRegion, List as ToastList } from '@kobalte/core/toast';
import type { OpenDatabase } from './types';
import { getConfig, saveConfig } from './commands';
import { FileExplorer } from './components/FileExplorer';
import { DatabasePane } from './components/DatabasePane/DatabasePane';
import { GameViewer } from './components/GameViewer/GameViewer';
import './App.css';
import './toasts.css';

const DEFAULT_SIDEBAR_WIDTH = 260;
const MIN_SIDEBAR_WIDTH = 180;
const MAX_SIDEBAR_WIDTH = 500;

function getGameViewerParams(): { dbPath: string; gameId: number } | null {
  const params = new URLSearchParams(window.location.search);
  const dbPath = params.get('db');
  const gameId = params.get('game');
  if (dbPath && gameId) {
    return { dbPath, gameId: parseInt(gameId, 10) };
  }
  return null;
}

export function App() {
  const [gameViewerParams] = createSignal(getGameViewerParams());

  if (gameViewerParams()) {
    const params = gameViewerParams()!;
    return (
      <>
        <GameViewer dbPath={params.dbPath} gameId={params.gameId} />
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
    setOpenDatabase(db);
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
            <span class="app-layout__welcome-icon">♟</span>
            <p>Open a chess database to browse games</p>
          </div>
        }>
          {(db) => <DatabasePane database={db} onClose={handleCloseDatabase} />}
        </Show>
      </main>
      <ToastRegion class="toast-region">
        <ToastList class="toast-list" />
      </ToastRegion>
    </div>
  );
}
