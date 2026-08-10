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
