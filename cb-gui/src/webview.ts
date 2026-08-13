import { loadGameWindowSize } from './utils';

export function openGameWindow(label: string, url: string, title: string): void {
  const size = loadGameWindowSize();
  import('@tauri-apps/api/webviewWindow').then(({ WebviewWindow }) => {
    new WebviewWindow(label, {
      url,
      title,
      width: size?.width ?? 1000,
      height: size?.height ?? 700,
      center: true,
    });
  });
}

export async function setCurrentWindowTitle(title: string): Promise<void> {
  document.title = title;
  try {
    const { getCurrentWebviewWindow } = await import('@tauri-apps/api/webviewWindow');
    await getCurrentWebviewWindow().setTitle(title);
  } catch {
    // best-effort
  }
}

export async function getCurrentWindowLabel(): Promise<string | null> {
  try {
    const { getCurrentWebviewWindow } = await import('@tauri-apps/api/webviewWindow');
    return getCurrentWebviewWindow().label;
  } catch {
    return null;
  }
}

export function closeCurrentWindow(): void {
  import('@tauri-apps/api/webviewWindow').then(({ getCurrentWebviewWindow }) => {
    getCurrentWebviewWindow().close();
  }).catch(() => {});
}
