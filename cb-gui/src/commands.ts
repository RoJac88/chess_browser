import { invoke } from '@tauri-apps/api/core';
import type { FsEntry, GameRecord, GameViewData, MoveResultDto, VariationPositions } from './types';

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

export function loadGame(dbPath: string, gameId: number): Promise<GameViewData> {
  return invoke<GameViewData>('load_game', { path: dbPath, gameId });
}

export function validateMove(fen: string, uci: string): Promise<MoveResultDto> {
  return invoke<MoveResultDto>('validate_move', { fen, uci });
}

export function getVariationPositions(initialFen: string, moves: string[]): Promise<VariationPositions> {
  return invoke<VariationPositions>('get_variation_positions', { initialFen, moves });
}
