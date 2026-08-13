import { createEffect, createSignal, onCleanup, onMount } from 'solid-js';
import { listen } from '@tauri-apps/api/event';
import { getConfig } from '../commands';
import { loadColumnWidths, saveColumnWidths, loadDefaultSortColumn, saveDefaultSortColumn, loadDefaultSortDirection, saveDefaultSortDirection } from '../utils';
import type { ColumnDefault } from '../utils';
import type { GameRecord, SortState } from '../types';

export function useTauriEvent<T = unknown>(event: string, handler: (payload: T) => void): void {
  createEffect(() => {
    let unlisten: (() => void) | undefined;
    listen<T>(event, (e) => handler(e.payload)).then((fn) => {
      unlisten = fn;
    });
    onCleanup(() => unlisten?.());
  });
}

const SORTABLE_COLUMNS: readonly (keyof GameRecord)[] = [
  'id', 'white', 'black', 'white_elo', 'black_elo', 'event', 'date', 'result', 'moves', 'site', 'round',
];

export function usePersistedSort() {
  const savedCol = loadDefaultSortColumn() as keyof GameRecord | null;
  const savedDir = loadDefaultSortDirection();
  const [sortState, setSortState] = createSignal<SortState>({
    column: savedCol && SORTABLE_COLUMNS.includes(savedCol) ? savedCol : 'date',
    direction: savedDir ?? 'desc',
  });

  const handleSortChange = (column: keyof GameRecord) => {
    setSortState((prev) => {
      if (prev.column === column) {
        return { column, direction: prev.direction === 'asc' ? 'desc' : 'asc' };
      }
      return { column, direction: 'asc' };
    });
  };

  createEffect(() => {
    const s = sortState();
    saveDefaultSortColumn(s.column);
    saveDefaultSortDirection(s.direction);
  });

  return { sortState, handleSortChange };
}

export function useSelectionState() {
  const [selection, setSelection] = createSignal<Set<number>>(new Set());
  const [lastClickedIndex, setLastClickedIndex] = createSignal<number | null>(null);

  const handleSelectionChange = (keys: Set<number>, lastClicked: number | null) => {
    setSelection(keys);
    setLastClickedIndex(lastClicked);
  };

  const clearSelection = () => {
    setSelection(new Set<number>());
    setLastClickedIndex(null);
  };

  return { selection, setSelection, lastClickedIndex, handleSelectionChange, clearSelection };
}

export function useColumnWidths() {
  const [columnWidths, setColumnWidths] = createSignal<Record<string, number>>(loadColumnWidths());

  const handleColumnResize = (key: string, width: number) => {
    setColumnWidths((prev) => {
      const next = { ...prev, [key]: width };
      saveColumnWidths(next);
      return next;
    });
  };

  return { columnWidths, handleColumnResize };
}

export function useColumnDefaults() {
  const [columnDefaults, setColumnDefaults] = createSignal<ColumnDefault[]>([]);

  onMount(() => {
    getConfig().then(config => {
      if (config.columns) {
        setColumnDefaults(config.columns);
      }
    }).catch(() => {});
  });

  return { columnDefaults };
}
