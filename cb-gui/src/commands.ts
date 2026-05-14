import { invoke } from '@tauri-apps/api/core';
import type { FsEntry, GameRecord, GameFilter, GameViewData, MoveResultDto } from './types';

export function listDirectory(path: string): Promise<FsEntry[]> {
  return invoke<FsEntry[]>('list_directory', { path });
}

export function getDefaultDirectory(): Promise<string> {
  return invoke<string>('get_default_directory');
}

export function openDatabase(path: string): Promise<void> {
  return invoke<void>('open_database', { path });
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


