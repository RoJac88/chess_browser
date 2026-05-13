export function parentPath(path: string): string {
  const normalized = path.replace(/\/+$/, '') || '/';
  if (normalized === '/') return '/';
  const parts = normalized.split('/');
  parts.pop();
  return parts.join('/') || '/';
}
