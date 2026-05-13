import { createSignal, Show } from 'solid-js';
import type { OpenDatabase } from './types';
import { FileExplorer } from './components/FileExplorer';
import { DatabasePane } from './components/DatabasePane/DatabasePane';
import './App.css';

export function App() {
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
