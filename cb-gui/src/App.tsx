import { createSignal, Show } from 'solid-js';
import type { OpenDatabase } from './types';
import { FileExplorer } from './components/FileExplorer';
import { DatabasePane } from './components/DatabasePane/DatabasePane';
import { GameViewer } from './components/GameViewer/GameViewer';
import './App.css';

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
    return <GameViewer dbPath={params.dbPath} gameId={params.gameId} />;
  }

  const [openDatabase, setOpenDatabase] = createSignal<OpenDatabase | null>(null);

  const handleDatabaseOpen = (db: OpenDatabase) => {
    setOpenDatabase(db);
  };

  const handleCloseDatabase = () => {
    setOpenDatabase(null);
  };

  return (
    <div class="app-layout">
      <div class="app-layout__sidebar">
        <FileExplorer onDatabaseOpen={handleDatabaseOpen} />
      </div>
      <main class="app-layout__main">
        <Show when={openDatabase()} fallback={
          <div class="app-layout__welcome">
            <span class="app-layout__welcome-icon">♟</span>
            <p>Open a chess database to browse games</p>
          </div>
        }>
          {(db) => <DatabasePane database={db()} onClose={handleCloseDatabase} />}
        </Show>
      </main>
    </div>
  );
}
