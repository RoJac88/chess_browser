import { onMount, onCleanup, createEffect } from 'solid-js';
import { Chessground } from '@lichess-org/chessground';
import type { Key, Dests } from '@lichess-org/chessground/types';
import '@lichess-org/chessground/assets/chessground.base.css';
import '@lichess-org/chessground/assets/chessground.brown.css';
import '@lichess-org/chessground/assets/chessground.cburnett.css';
import { getConfig } from '../../commands';
import './Chessboard.css';

type CgApi = ReturnType<typeof Chessground>;

interface ChessboardProps {
  fen: string;
  turnColor: 'white' | 'black';
  isCheck: boolean;
  lastMove: [string, string] | null;
  legalMoves: Record<string, string[]>;
  onUserMove: (from: string, to: string) => void;
  boardResizeKey?: number;
}

function toDests(legalMoves: Record<string, string[]>): Dests {
  const map = new Map<Key, Key[]>();
  for (const [from, tos] of Object.entries(legalMoves)) {
    map.set(from as Key, tos.map(t => t as Key));
  }
  return map;
}

export function Chessboard(props: ChessboardProps) {
  let boardEl!: HTMLDivElement;
  let api: CgApi | null = null;
  let lastFen = '';
  let prevResizeKey: number | undefined;

  const afterCallback = (orig: Key, dest: Key) => {
    props.onUserMove(orig, dest);
  };

  const DEFAULT_ANIMATION_DURATION = 150;

  onMount(async () => {
    let animationDuration = DEFAULT_ANIMATION_DURATION;
    try {
      const config = await getConfig();
      if (config.boardAnimationDuration != null && config.boardAnimationDuration > 0) {
        animationDuration = config.boardAnimationDuration;
      }
    } catch {
      // use default
    }

    api = Chessground(boardEl, {
      fen: props.fen,
      orientation: 'white',
      turnColor: props.turnColor,
      check: props.isCheck,
      lastMove: props.lastMove ? [props.lastMove[0] as Key, props.lastMove[1] as Key] : undefined,
      coordinates: true,
      autoCastle: true,
      highlight: {
        lastMove: true,
        check: true,
      },
      animation: {
        enabled: true,
        duration: animationDuration,
      },
      movable: {
        free: false,
        color: props.turnColor,
        dests: toDests(props.legalMoves),
        events: {
          after: afterCallback,
        },
      },
      draggable: {
        enabled: true,
        showGhost: true,
      },
    });

    onCleanup(() => {
      if (api) {
        api.destroy();
        api = null;
      }
    });
  });

  createEffect(() => {
    const fen = props.fen;
    const turnColor = props.turnColor;
    const isCheck = props.isCheck;
    const lastMove = props.lastMove;
    const legalMoves = props.legalMoves;
    const resizeKey = props.boardResizeKey;

    if (api) {
      if (resizeKey !== prevResizeKey) {
        prevResizeKey = resizeKey;
        api.redrawAll();
        lastFen = fen;
        return;
      }

      if (fen === lastFen) return;
      api.set({
        fen,
        turnColor,
        check: isCheck,
        lastMove: lastMove ? [lastMove[0] as Key, lastMove[1] as Key] : undefined,
        movable: {
          free: false,
          color: turnColor,
          dests: toDests(legalMoves),
          events: {
            after: afterCallback,
          },
        },
      });
      lastFen = fen;
    }
  });

  return <div ref={boardEl} class="chessboard" />;
}
