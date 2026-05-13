import { createSignal, onMount, Show } from 'solid-js';
import { Alert } from '@kobalte/core/alert';
import { Separator } from '@kobalte/core/separator';
import { FsEntry, OpenDatabase } from '../types';
import { listDirectory, getDefaultDirectory, openDatabase } from '../commands';
import { parentPath } from '../utils';
import { AddressBar } from './AddressBar';
import { EntryList } from './EntryList';

const FALLBACK_PATH = '/';

interface FileExplorerProps {
  onDatabaseOpen?: (db: OpenDatabase) => void;
}

export function FileExplorer(props: FileExplorerProps) {
  const [currentPath, setCurrentPath] = createSignal(FALLBACK_PATH);
  const [entries, setEntries] = createSignal<FsEntry[]>([]);
  const [selectedIndex, setSelectedIndex] = createSignal<number | null>(null);
  const [error, setError] = createSignal<string | null>(null);

  const loadDirectory = async (path: string) => {
    setSelectedIndex(null);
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
      const home = await getDefaultDirectory();
      setCurrentPath(home);
      await loadDirectory(home);
    } catch {
      await loadDirectory(FALLBACK_PATH);
    }
  });

  const navigateTo = async (path: string) => {
    setCurrentPath(path);
    await loadDirectory(path);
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
  };

  const handleActivate = async (entry: FsEntry) => {
    if (entry.entry_type === 'database') {
      try {
        await openDatabase(entry.path);
        props.onDatabaseOpen?.({ path: entry.path, name: entry.name });
      } catch (e) {
        setError(`Failed to open database: ${e}`);
      }
    } else if (entry.entry_type === 'directory') {
      await navigateTo(entry.path);
    }
  };

  const handleClearSelection = () => {
    setSelectedIndex(null);
  };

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

  return (
    <div class="file-explorer">
      <AddressBar
        path={currentPath()}
        error={error()}
        onNavigate={handleNavigate}
        onUp={handleUp}
        upDisabled={isRoot()}
      />
      <Separator class="file-explorer__separator" />
      <Show when={error()}>
        <Alert class="file-explorer__error">{error()}</Alert>
      </Show>
      <EntryList
        entries={entries()}
        selectedIndex={selectedIndex()}
        onSelect={handleSelect}
        onActivate={handleActivate}
        onClearSelection={handleClearSelection}
        onKeyDown={handleKeyDown}
      />
    </div>
  );
}
