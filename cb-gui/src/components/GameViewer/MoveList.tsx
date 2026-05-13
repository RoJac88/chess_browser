import { createMemo, For, Show } from 'solid-js';
import type { AnnotatedGame, AnnotatedMove, MoveEntry } from '../../types';
import { nagSymbolStr } from './nagSymbols';
import './MoveList.css';

interface MoveListProps {
  annotations: AnnotatedGame | null;
  sans: string[];
  mainlineMoveCount: number;
  currentPly: number;
  currentPath: number[];
  onJumpToPly: (ply: number, path?: number[]) => void;
  onContextMenu: (e: MouseEvent, ply: number) => void;
}

function flattenMoves(
  moves: AnnotatedMove[],
  startPly: number,
  isVariation: boolean,
  variationDepth: number,
  variationIndex: number,
  path: number[],
): MoveEntry[] {
  const entries: MoveEntry[] = [];
  let ply = startPly;

  for (let i = 0; i < moves.length; i++) {
    const move = moves[i];
    const moveNumber = Math.floor(ply / 2) + 1;
    const isWhite = ply % 2 === 0;

    entries.push({
      ply,
      san: move.san,
      uci: move.uci,
      nags: move.nags,
      comment: move.comment,
      is_variation: isVariation,
      variation_depth: variationDepth,
      variation_index: variationIndex,
      variation_path: [...path],
      move_number: moveNumber,
      is_white: isWhite,
    });

    ply++;

    if (move.variations.length > 0) {
      for (let v = 0; v < move.variations.length; v++) {
        const varPath = [...path, i, v];
        const varEntries = flattenMoves(
          move.variations[v],
          entries[entries.length - 1].ply - ply + startPly + 1,
          true,
          variationDepth + 1,
          v,
          varPath,
        );
        const varStartPly = entries[entries.length - 1].ply;
        for (const ve of varEntries) {
          ve.ply = varStartPly + (ve.ply - startPly);
          ve.variation_path = varPath;
        }
        entries.push(...varEntries);
      }
    }
  }

  return entries;
}

function buildMoveEntries(
  annotations: AnnotatedGame | null,
  sans: string[],
  mainlineMoveCount: number,
): MoveEntry[] {
  if (!annotations) {
    const entries: MoveEntry[] = [];
    for (let i = 0; i < mainlineMoveCount; i++) {
      const moveNumber = Math.floor(i / 2) + 1;
      const isWhite = i % 2 === 0;
      const san = sans[i] ?? '';
      entries.push({
        ply: i + 1,
        san,
        uci: '',
        nags: [],
        comment: null,
        is_variation: false,
        variation_depth: 0,
        variation_index: 0,
        variation_path: [],
        move_number: moveNumber,
        is_white: isWhite,
      });
    }
    return entries;
  }

  return flattenMoves(annotations.moves, 1, false, 0, 0, []);
}

export function MoveList(props: MoveListProps) {
  const moveEntries = createMemo(() =>
    buildMoveEntries(props.annotations, props.sans, props.mainlineMoveCount)
  );

  const isCurrentMove = (entry: MoveEntry): boolean => {
    if (entry.ply !== props.currentPly) return false;
    return pathsMatch(entry.variation_path, props.currentPath);
  };

  const pathsMatch = (a: number[], b: number[]): boolean => {
    if (a.length !== b.length) return false;
    for (let i = 0; i < a.length; i++) {
      if (a[i] !== b[i]) return false;
    }
    return true;
  };

  return (
    <div class="move-list">
      <For each={moveEntries()}>
        {(entry, index) => {
          const showMoveNumber = entry.is_white || index() === 0 ||
            (index() > 0 && moveEntries()[index() - 1].is_variation !== entry.is_variation) ||
            (index() > 0 && moveEntries()[index() - 1].variation_depth !== entry.variation_depth);

          return (
            <span
              class="move-entry"
              classList={{
                'move-entry--current': isCurrentMove(entry),
                'move-entry--variation': entry.is_variation,
                [`move-entry--depth-${Math.min(entry.variation_depth, 3)}`]: entry.is_variation,
              }}
              data-ply={entry.ply}
              onClick={() => props.onJumpToPly(entry.ply, entry.variation_path.length > 0 ? entry.variation_path : undefined)}
              onContextMenu={(e) => props.onContextMenu(e, entry.ply)}
            >
              <Show when={showMoveNumber}>
                <span class="move-entry__number">
                  {entry.is_white ? `${entry.move_number}.` : `${entry.move_number}...`}
                </span>
              </Show>
              <span class="move-entry__san">{entry.san}</span>
              <Show when={entry.nags.length > 0}>
                <span class="move-entry__nags">
                  {entry.nags.map(n => nagSymbolStr(n)).join('')}
                </span>
              </Show>
              <Show when={entry.comment}>
                <span class="move-entry__comment">{` {${entry.comment}}`}</span>
              </Show>
            </span>
          );
        }}
      </For>
    </div>
  );
}
