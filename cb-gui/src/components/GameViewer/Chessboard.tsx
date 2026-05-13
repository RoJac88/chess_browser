import { onMount, onCleanup, createEffect } from 'solid-js';
import { Chessground } from '@lichess-org/chessground';
import type { Key, Dests } from '@lichess-org/chessground/types';
import '@lichess-org/chessground/assets/chessground.base.css';
import '@lichess-org/chessground/assets/chessground.brown.css';
import '@lichess-org/chessground/assets/chessground.cburnett.css';
import './Chessboard.css';

type CgApi = ReturnType<typeof Chessground>;

interface ChessboardProps {
  fen: string;
  turnColor: 'white' | 'black';
  isCheck: boolean;
  lastMove: [string, string] | null;
  legalMoves: Record<string, string[]>;
  onUserMove: (from: string, to: string) => void;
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

  const afterCallback = (orig: Key, dest: Key) => {
    props.onUserMove(orig, dest);
  };

  onMount(() => {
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
        duration: 150,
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
  });

  onCleanup(() => {
    if (api) {
      api.destroy();
      api = null;
    }
  });

  createEffect(() => {
    const fen = props.fen;
    const turnColor = props.turnColor;
    const isCheck = props.isCheck;
    const lastMove = props.lastMove;
    const legalMoves = props.legalMoves;

    if (api) {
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
    }
  });

  return <div ref={boardEl} class="chessboard" />;
}
