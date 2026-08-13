export const GAME_TRANSFER_MIME = 'application/x-chess-browser-games';

export interface GameTransferPayload {
  version: 1;
  sourceKind: 'chess_browser' | 'pgn' | 'clipboard';
  sourcePath: string;
  sourcePane: 'system' | 'scratch' | null;
  sourceIds: number[];
  sourceName: string;
  count: number;
}

export interface GameTransferDestination {
  kind: 'chess_browser' | 'pgn' | 'clipboard';
  path: string;
  pane: 'system' | 'scratch' | null;
  name: string;
}

export function setGameTransfer(e: DragEvent, payload: GameTransferPayload): void {
  const text = JSON.stringify(payload);
  e.dataTransfer?.setData(GAME_TRANSFER_MIME, text);
  e.dataTransfer?.setData('text/plain', 'Chess Browser game selection');
  if (e.dataTransfer) e.dataTransfer.effectAllowed = 'copy';
}

export function readGameTransfer(e: DragEvent): GameTransferPayload | null {
  const raw = e.dataTransfer?.getData(GAME_TRANSFER_MIME);
  if (!raw) return null;
  try {
    const value = JSON.parse(raw) as Partial<GameTransferPayload>;
    if (
      value.version !== 1 ||
      !Array.isArray(value.sourceIds) ||
      value.sourceIds.some((id) => !Number.isInteger(id)) ||
      (value.sourceKind !== 'chess_browser' && value.sourceKind !== 'pgn' && value.sourceKind !== 'clipboard')
    ) return null;
    return value as GameTransferPayload;
  } catch {
    return null;
  }
}
