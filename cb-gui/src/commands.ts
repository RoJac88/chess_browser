import { Channel, invoke } from '@tauri-apps/api/core';
import type { FsEntry, GameRecord, GameFilter, GameViewData, MoveResultDto, FileProperties } from './types';

export function listDirectory(path: string): Promise<FsEntry[]> {
  return invoke<FsEntry[]>('list_directory', { path });
}

export function getDefaultDirectory(): Promise<string> {
  return invoke<string>('get_default_directory');
}

export function openDatabase(path: string): Promise<void> {
  return invoke<void>('open_database', { path });
}

export function createDatabase(parentPath: string, name: string): Promise<FsEntry> {
  return invoke<FsEntry>('create_database', { parentPath, name });
}

export function listGames(path: string): Promise<GameRecord[]> {
  return invoke<GameRecord[]>('list_games', { path });
}

export function filterGames(path: string, filter: GameFilter): Promise<GameRecord[]> {
  return invoke<GameRecord[]>('filter_games', { path, filter });
}

export function loadGame(dbPath: string, gameId: number): Promise<GameViewData> {
  return invoke<GameViewData>('load_game', { path: dbPath, gameId });
}

export function validateMove(fen: string, uci: string): Promise<MoveResultDto> {
  return invoke<MoveResultDto>('validate_move', { fen, uci });
}

export interface BoardStateInfo {
  label: string;
  title: string;
  fen: string;
}

export function setBoardState(label: string, title: string, fen: string): Promise<void> {
  return invoke<void>('set_board_state', { label, title, fen });
}

export function removeBoardState(label: string): Promise<void> {
  return invoke<void>('remove_board_state', { label });
}

export function listBoardStates(): Promise<BoardStateInfo[]> {
  return invoke<BoardStateInfo[]>('list_board_states');
}

export interface Config {
  lastOpenedDirectory: string | null;
  favorites: string[];
  sidebarWidth: number | null;
}

export function getConfig(): Promise<Config> {
  return invoke<Config>('get_config');
}

export function saveConfig(config: Config): Promise<void> {
  return invoke<void>('save_config', { config });
}

export function resolveFavorites(paths: string[]): Promise<FsEntry[]> {
  return invoke<FsEntry[]>('resolve_favorites', { paths });
}

export interface IngestReport {
  file: string;
  gamesAdded: number;
  gamesSkipped: number;
  errors: [number, string][];
  error?: string | null;
}

export function importPgns(dbPath: string, pgnPaths: string[]): Promise<IngestReport[]> {
  return invoke<IngestReport[]>('import_pgns', { dbPath, pgnPaths });
}

export interface ImportProgressDto {
  index: number;
  total: number;
  file: string;
  gamesAdded: number;
  gamesSkipped: number;
  errors: [number, string][];
  error?: string | null;
  done: boolean;
}

export function importPgnsWithProgress(
  dbPath: string,
  pgnPaths: string[],
  onProgress: (p: ImportProgressDto) => void,
): Promise<IngestReport[]> {
  const channel = new Channel<ImportProgressDto>();
  channel.onmessage = (p) => onProgress(p);
  return invoke<IngestReport[]>('import_pgns_with_progress', { dbPath, pgnPaths, onProgress: channel });
}

export function getFileProperties(path: string): Promise<FileProperties> {
  return invoke<FileProperties>('get_file_properties', { path });
}


