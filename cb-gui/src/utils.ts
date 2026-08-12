export function parentPath(path: string): string {
  const normalized = path.replace(/\/+$/, '') || '/';
  if (normalized === '/') return '/';
  const parts = normalized.split('/');
  parts.pop();
  return parts.join('/') || '/';
}

export function hashString(s: string): string {
  let h = 0x811c9dc5;
  for (let i = 0; i < s.length; i++) {
    h ^= s.charCodeAt(i);
    h = Math.imul(h, 0x01000193);
  }
  return (h >>> 0).toString(36);
}

const COLUMN_WIDTHS_KEY = 'chessBrowser.columnWidths';

export function loadColumnWidths(): Record<string, number> {
  try {
    const raw = localStorage.getItem(COLUMN_WIDTHS_KEY);
    if (!raw) return {};
    const parsed = JSON.parse(raw) as Record<string, unknown>;
    const result: Record<string, number> = {};
    for (const [key, value] of Object.entries(parsed)) {
      if (typeof value === 'number' && isFinite(value)) result[key] = value;
    }
    return result;
  } catch {
    return {};
  }
}

export function saveColumnWidths(widths: Record<string, number>): void {
  try {
    localStorage.setItem(COLUMN_WIDTHS_KEY, JSON.stringify(widths));
  } catch {
    // ignore storage failures
  }
}

function loadNumber(key: string): number | null {
  try {
    const raw = localStorage.getItem(key);
    if (raw == null) return null;
    const n = Number(raw);
    return isFinite(n) ? n : null;
  } catch {
    return null;
  }
}

function saveNumber(key: string, value: number | null): void {
  try {
    if (value == null) localStorage.removeItem(key);
    else localStorage.setItem(key, String(value));
  } catch {}
}

function loadString(key: string): string | null {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}

function saveString(key: string, value: string | null): void {
  try {
    if (value == null) localStorage.removeItem(key);
    else localStorage.setItem(key, value);
  } catch {}
}

export function loadSidebarWidth(): number | null {
  return loadNumber('chessBrowser.sidebarWidth');
}

export function saveSidebarWidth(width: number): void {
  saveNumber('chessBrowser.sidebarWidth', width);
}

export function loadLastOpenedDir(): string | null {
  return loadString('chessBrowser.lastOpenedDir');
}

export function saveLastOpenedDir(dir: string): void {
  saveString('chessBrowser.lastOpenedDir', dir);
}

export function loadDefaultSortColumn(): string | null {
  return loadString('chessBrowser.defaultSortColumn');
}

export function saveDefaultSortColumn(column: string): void {
  saveString('chessBrowser.defaultSortColumn', column);
}

export function loadDefaultSortDirection(): 'asc' | 'desc' | null {
  const v = loadString('chessBrowser.defaultSortDirection');
  return v === 'asc' || v === 'desc' ? v : null;
}

export function saveDefaultSortDirection(direction: 'asc' | 'desc'): void {
  saveString('chessBrowser.defaultSortDirection', direction);
}

export function loadGameWindowSize(): { width: number; height: number } | null {
  const w = loadNumber('chessBrowser.gameWindowWidth');
  const h = loadNumber('chessBrowser.gameWindowHeight');
  if (w != null && h != null) return { width: w, height: h };
  return null;
}

export function saveGameWindowSize(width: number, height: number): void {
  saveNumber('chessBrowser.gameWindowWidth', width);
  saveNumber('chessBrowser.gameWindowHeight', height);
}

export function loadActiveTab(): string | null {
  return loadString('chessBrowser.activeTab');
}

export function saveActiveTab(tab: string): void {
  saveString('chessBrowser.activeTab', tab);
}

export function loadClipboardPane(): string | null {
  return loadString('chessBrowser.clipboardPane');
}

export function saveClipboardPane(pane: string): void {
  saveString('chessBrowser.clipboardPane', pane);
}

export function loadMovesWidth(): number | null {
  return loadNumber('chessBrowser.movesWidth');
}

export function saveMovesWidth(width: number): void {
  saveNumber('chessBrowser.movesWidth', width);
}

export interface ColumnDefault {
  key: string;
  visible?: boolean;
  width?: number;
}

export function applyColumnDefaults<T extends { key: string; visible: boolean; width: number }>(
  columns: T[],
  overrides: ColumnDefault[],
): T[] {
  const byKey = new Map(overrides.map(o => [o.key, o]));
  return columns.map(col => {
    const override = byKey.get(col.key);
    if (!override) return col;
    return {
      ...col,
      visible: override.visible ?? col.visible,
      width: override.width ?? col.width,
    };
  });
}

// snake_case to kebab-case
export function toKebabCase(str: string): string {
  return str.replace(/_/g, '-');
}

// kebab-case to snake_case
export function toSnakeCase(str: string): string {
  return str.replace(/-/g, '_');
}

// Apply theme CSS variables to :root
let appliedThemeVars: string[] = [];

export function applyTheme(
  themeName: string,
  themes: Record<string, Record<string, string>> | null
): void {
  const theme = themes?.[themeName];
  if (!theme) return;

  const root = document.documentElement;
  appliedThemeVars = [];
  for (const [key, value] of Object.entries(theme)) {
    const cssVar = `--${toKebabCase(key)}`;
    root.style.setProperty(cssVar, value);
    appliedThemeVars.push(cssVar);
  }
}

// Revert any applied theme overrides, falling back to the base theme.css values
export function applyDefaultTheme(): void {
  const root = document.documentElement;
  for (const cssVar of appliedThemeVars) {
    root.style.removeProperty(cssVar);
  }
  appliedThemeVars = [];
}

export function getThemeNames(
  themes: Record<string, Record<string, string>> | null
): string[] {
  return themes ? Object.keys(themes) : [];
}

// Capitalize first letter for display
export function capitalize(str: string): string {
  return str.charAt(0).toUpperCase() + str.slice(1);
}
