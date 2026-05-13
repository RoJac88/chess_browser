import {
  createSignal,
  onMount,
  onCleanup,
  Show,
  createMemo,
} from 'solid-js';
import type { GameViewData, AnnotatedMove, VariationPositions, MoveResultDto } from '../../types';
import { loadGame, validateMove, getVariationPositions } from '../../commands';
import { Chessboard } from './Chessboard';
import { MoveList } from './MoveList';
import { VariationSelector } from './VariationSelector';
import { InsertMoveDialog } from './InsertMoveDialog';
import './GameViewer.css';

interface GameViewerProps {
  dbPath: string;
  gameId: number;
}

interface VariationCache {
  positions: VariationPositions;
  parentPly: number;
  parentPath: number[];
  variationIndex: number;
}

export function GameViewer(props: GameViewerProps) {
  const [gameData, setGameData] = createSignal<GameViewData | null>(null);
  const [currentPly, setCurrentPly] = createSignal(0);
  const [currentPath, setCurrentPath] = createSignal<number[]>([]);
  const [variationCaches, setVariationCaches] = createSignal<VariationCache[]>([]);
  const [loading, setLoading] = createSignal(true);
  const [error, setError] = createSignal<string | null>(null);
  const [showVariationSelector, setShowVariationSelector] = createSignal(false);
  const [pendingForwardPly, setPendingForwardPly] = createSignal<number | null>(null);
  const [showInsertDialog, setShowInsertDialog] = createSignal(false);
  const [pendingInsertUci, setPendingInsertUci] = createSignal<string | null>(null);
  const [contextMenu, setContextMenu] = createSignal<{ x: number; y: number; ply: number } | null>(null);
  const [movesWidth, setMovesWidth] = createSignal(320);
  const [isResizing, setIsResizing] = createSignal(false);

  onMount(async () => {
    try {
      const data = await loadGame(props.dbPath, props.gameId);
      setGameData(data);
    } catch (e) {
      setError(String(e));
    } finally {
      setLoading(false);
    }
  });

  function findVariationCache(path: number[]): VariationCache | null {
    const caches = variationCaches();
    for (const c of caches) {
      if (pathsEqual(c.parentPath, path)) {
        return c;
      }
    }
    return null;
  }

  function pathsEqual(a: number[], b: number[]): boolean {
    if (a.length !== b.length) return false;
    for (let i = 0; i < a.length; i++) {
      if (a[i] !== b[i]) return false;
    }
    return true;
  }

  function getVariationMoves(path: number[]): AnnotatedMove[] {
    const data = gameData()!;
    if (!data.annotations) return [];
    let current: AnnotatedMove[] = data.annotations.moves;
    for (let i = 0; i < path.length; i += 2) {
      const moveIdx = path[i];
      const varIdx = path[i + 1];
      const move = current[moveIdx];
      if (!move || move.variations.length === 0) return [];
      current = move.variations[varIdx] ?? [];
    }
    return current;
  }

  function getFenAtPly(ply: number): string {
    const data = gameData()!;
    const path = currentPath();
    if (path.length === 0) {
      return data.fens[ply] ?? data.initial_fen;
    }
    const cache = findVariationCache(path);
    if (cache) {
      const offset = cache.parentPly;
      const localPly = ply - offset;
      if (localPly >= 0 && localPly < cache.positions.fens.length) {
        return cache.positions.fens[localPly];
      }
    }
    return data.fens[ply] ?? data.initial_fen;
  }

  function getTurnColorAtPly(ply: number): 'white' | 'black' {
    const data = gameData()!;
    const path = currentPath();
    if (path.length === 0) {
      return data.turn_colors[ply] ?? 'white';
    }
    const cache = findVariationCache(path);
    if (cache) {
      const offset = cache.parentPly;
      const localPly = ply - offset;
      if (localPly >= 0 && localPly < cache.positions.turn_colors.length) {
        return cache.positions.turn_colors[localPly];
      }
    }
    return data.turn_colors[ply] ?? 'white';
  }

  function getIsCheckAtPly(ply: number): boolean {
    const data = gameData()!;
    const path = currentPath();
    if (path.length === 0) {
      return data.is_check[ply] ?? false;
    }
    const cache = findVariationCache(path);
    if (cache) {
      const offset = cache.parentPly;
      const localPly = ply - offset;
      if (localPly >= 0 && localPly < cache.positions.is_check.length) {
        return cache.positions.is_check[localPly];
      }
    }
    return data.is_check[ply] ?? false;
  }

  function getLegalMovesAtPly(ply: number): Record<string, string[]> {
    const data = gameData()!;
    const path = currentPath();
    if (path.length === 0) {
      return data.legal_moves[ply] ?? {};
    }
    const cache = findVariationCache(path);
    if (cache) {
      const offset = cache.parentPly;
      const localPly = ply - offset;
      if (localPly >= 0 && localPly < cache.positions.legal_moves.length) {
        return cache.positions.legal_moves[localPly];
      }
    }
    return data.legal_moves[ply] ?? {};
  }

  function getUciAtPly(ply: number): string | null {
    const data = gameData()!;
    const path = currentPath();
    if (!data.annotations) return null;

    if (path.length === 0) {
      const moveIdx = ply - 1;
      if (moveIdx >= 0 && moveIdx < data.annotations.moves.length) {
        return data.annotations.moves[moveIdx].uci;
      }
      return null;
    }

    const variationMoves = getVariationMoves(path);
    const cache = findVariationCache(path);
    if (cache) {
      const offset = cache.parentPly;
      const localIdx = ply - offset - 1;
      if (localIdx >= 0 && localIdx < variationMoves.length) {
        return variationMoves[localIdx].uci;
      }
    }
    return null;
  }

  function getMoveCountInCurrentLine(): number {
    const data = gameData()!;
    const path = currentPath();
    if (path.length === 0) {
      return data.fens.length - 1;
    }
    const cache = findVariationCache(path);
    if (cache) {
      return cache.positions.fens.length - 1 + cache.parentPly;
    }
    return data.fens.length - 1;
  }

  const currentFen = createMemo(() => {
    if (!gameData()) return '';
    return getFenAtPly(currentPly());
  });

  const currentTurnColor = createMemo(() => {
    if (!gameData()) return 'white' as const;
    return getTurnColorAtPly(currentPly());
  });

  const currentIsCheck = createMemo(() => {
    if (!gameData()) return false;
    return getIsCheckAtPly(currentPly());
  });

  const currentLegalMoves = createMemo(() => {
    if (!gameData()) return {} as Record<string, string[]>;
    return getLegalMovesAtPly(currentPly());
  });

  const currentLastMove = createMemo((): [string, string] | null => {
    const ply = currentPly();
    if (ply === 0) return null;
    const uci = getUciAtPly(ply);
    if (!uci || uci.length < 4) return null;
    return [uci.substring(0, 2), uci.substring(2, 4)];
  });

  function goForward(mainlineOnly: boolean = false) {
    const data = gameData();
    if (!data) return;
    const ply = currentPly();
    const path = currentPath();

    let maxPly: number;
    let annotations: AnnotatedMove[];
    if (path.length === 0) {
      maxPly = data.fens.length - 1;
      annotations = data.annotations?.moves ?? [];
    } else {
      const cache = findVariationCache(path);
      if (!cache) return;
      maxPly = cache.parentPly + cache.positions.fens.length - 1;
      annotations = getVariationMoves(path);
    }

    if (ply >= maxPly) return;

    if (!mainlineOnly && path.length === 0) {
      const moveIdx = ply;
      if (moveIdx < annotations.length && annotations[moveIdx].variations.length > 0) {
        setPendingForwardPly(ply);
        setShowVariationSelector(true);
        return;
      }
    }

    setCurrentPly(ply + 1);
  }

  function goBackward() {
    const ply = currentPly();
    if (ply <= 0) return;
    setCurrentPly(ply - 1);
  }

  function goToStart() {
    setCurrentPly(0);
    setCurrentPath([]);
  }

  function goToEnd() {
    const maxPly = getMoveCountInCurrentLine();
    setCurrentPly(maxPly);
  }

  function jumpToPly(ply: number, path?: number[]) {
    if (path !== undefined) {
      setCurrentPath(path);
    }
    setCurrentPly(ply);
  }

  async function selectVariation(variationIndex: number) {
    setShowVariationSelector(false);
    const ply = pendingForwardPly();
    if (ply === null) return;

    const data = gameData();
    if (!data || !data.annotations) return;

    if (variationIndex === -1) {
      setCurrentPly(ply + 1);
      return;
    }

    const move = data.annotations.moves[ply];
    if (!move || variationIndex >= move.variations.length) return;

    const variation = move.variations[variationIndex];
    const variationUcis = variation.map(m => m.uci);
    const fenBeforeMove = data.fens[ply];

    try {
      const positions = await getVariationPositions(fenBeforeMove, variationUcis);
      const newPath = [ply, variationIndex];
      const cache: VariationCache = {
        positions,
        parentPly: ply,
        parentPath: [],
        variationIndex,
      };
      setVariationCaches(prev => [...prev, cache]);
      setCurrentPath(newPath);
      setCurrentPly(ply + 1);
    } catch (e) {
      console.error('Failed to load variation positions:', e);
    }
    setPendingForwardPly(null);
  }

  function cancelVariationSelector() {
    setShowVariationSelector(false);
    setPendingForwardPly(null);
  }

  async function handleUserMove(from: string, to: string) {
    const data = gameData();
    if (!data) return;

    const uci = from + to;
    const ply = currentPly();
    const path = currentPath();

    let nextMoveUci: string | null = null;

    if (path.length === 0 && data.annotations) {
      if (ply < data.annotations.moves.length) {
        nextMoveUci = data.annotations.moves[ply].uci;
      }
    } else if (path.length === 0 && !data.annotations) {
      if (ply < data.fens.length - 1) {
        nextMoveUci = '__unknown__';
      }
    } else if (path.length > 0) {
      const variationMoves = getVariationMoves(path);
      const cache = findVariationCache(path);
      if (cache) {
        const offset = cache.parentPly + 1;
        const localIdx = ply - offset;
        if (localIdx >= 0 && localIdx < variationMoves.length) {
          nextMoveUci = variationMoves[localIdx].uci;
        }
      }
    }

    if (nextMoveUci && uci === nextMoveUci) {
      goForward(false);
      return;
    }

    const maxPly = getMoveCountInCurrentLine();
    if (ply >= maxPly) {
      try {
        const result = await validateMove(currentFen(), uci);
        insertMoveAsMainline(uci, result);
      } catch {
        return;
      }
      return;
    }

    if (nextMoveUci && uci !== nextMoveUci) {
      try {
        await validateMove(currentFen(), uci);
        setPendingInsertUci(uci);
        setShowInsertDialog(true);
      } catch {
        return;
      }
    }
  }

  async function confirmInsertAsMainline() {
    const uci = pendingInsertUci();
    if (!uci) return;
    try {
      const result = await validateMove(currentFen(), uci);
      insertMoveAsMainline(uci, result);
    } catch {
      setShowInsertDialog(false);
      setPendingInsertUci(null);
    }
  }

  async function confirmInsertAsVariation() {
    const uci = pendingInsertUci();
    if (!uci) return;
    try {
      const result = await validateMove(currentFen(), uci);
      insertMoveAsVariation(uci, result);
    } catch {
      setShowInsertDialog(false);
      setPendingInsertUci(null);
    }
  }

  function insertMoveAsMainline(uci: string, result: MoveResultDto) {
    const ply = currentPly();
    setShowInsertDialog(false);
    setPendingInsertUci(null);

    const san = uci.substring(0, 2) + '-' + uci.substring(2, 4);
    const newMove: AnnotatedMove = { san, uci, nags: [], comment: null, variations: [] };

    setGameData(prev => {
      if (!prev) return prev;
      const newAnnotations = prev.annotations
        ? { ...prev.annotations, moves: [...prev.annotations.moves, newMove] }
        : { initial_comment: null, moves: [newMove] };
      return {
        ...prev,
        annotations: newAnnotations,
        fens: [...prev.fens, result.fen],
        turn_colors: [...prev.turn_colors, result.turn_color],
        is_check: [...prev.is_check, result.is_check],
        legal_moves: [...prev.legal_moves, result.legal_moves],
      };
    });
    setCurrentPly(ply + 1);
  }

  function insertMoveAsVariation(uci: string, _result: MoveResultDto) {
    const ply = currentPly();
    const path = currentPath();
    setShowInsertDialog(false);
    setPendingInsertUci(null);

    const san = uci.substring(0, 2) + '-' + uci.substring(2, 4);
    const newMove: AnnotatedMove = { san, uci, nags: [], comment: null, variations: [] };

    setGameData(prev => {
      if (!prev || !prev.annotations) return prev;
      const moves = [...prev.annotations.moves];
      if (path.length === 0 && ply < moves.length) {
        const updatedMove = { ...moves[ply] };
        updatedMove.variations = [...updatedMove.variations, [newMove]];
        moves[ply] = updatedMove;
      }
      return {
        ...prev,
        annotations: { ...prev.annotations, moves },
      };
    });
  }

  function cancelInsertDialog() {
    setShowInsertDialog(false);
    setPendingInsertUci(null);
  }

  function handleContextMenu(e: MouseEvent, ply: number) {
    e.preventDefault();
    setContextMenu({ x: e.clientX, y: e.clientY, ply });
  }

  function closeContextMenu() {
    setContextMenu(null);
  }

  function startResize(e: MouseEvent) {
    e.preventDefault();
    setIsResizing(true);
  }

  function handleMouseMove(e: MouseEvent) {
    if (!isResizing()) return;
    const newWidth = window.innerWidth - e.clientX;
    setMovesWidth(Math.max(200, Math.min(600, newWidth)));
  }

  function endResize() {
    setIsResizing(false);
  }

  function handleKeyDown(e: KeyboardEvent) {
    if (showVariationSelector() || showInsertDialog()) return;

    switch (e.key) {
        case 'ArrowRight':
        case 'j':
          e.preventDefault();
          goForward(false);
          break;
        case 'ArrowLeft':
        case 'k':
          e.preventDefault();
          goBackward();
          break;
      case 'ArrowUp':
        e.preventDefault();
        goToStart();
        break;
      case 'ArrowDown':
        e.preventDefault();
        goToEnd();
        break;
      case 'Escape':
        closeContextMenu();
        break;
    }
  }

  function handleWheel(e: WheelEvent) {
    e.preventDefault();
    if (e.deltaY > 0) {
      goForward(true);
    } else if (e.deltaY < 0) {
      goBackward();
    }
  }

  onMount(() => {
    window.addEventListener('keydown', handleKeyDown);
    window.addEventListener('mousemove', handleMouseMove);
    window.addEventListener('mouseup', endResize);
    onCleanup(() => {
      window.removeEventListener('keydown', handleKeyDown);
      window.removeEventListener('mousemove', handleMouseMove);
      window.removeEventListener('mouseup', endResize);
    });
  });

  return (
    <div class="game-viewer" classList={{ 'game-viewer--resizing': isResizing() }}>
      <Show when={loading()}>
        <div class="game-viewer__loading">Loading game...</div>
      </Show>
      <Show when={error()}>
        <div class="game-viewer__error">{error()}</div>
      </Show>
      <Show when={gameData() && !loading()}>
        <div class="game-viewer__content">
          <div class="game-viewer__board-area" onWheel={handleWheel}>
            <Chessboard
              fen={currentFen()}
              turnColor={currentTurnColor()}
              isCheck={currentIsCheck()}
              lastMove={currentLastMove()}
              legalMoves={currentLegalMoves()}
              onUserMove={handleUserMove}
            />
          </div>
          <div class="game-viewer__divider" onMouseDown={startResize} />
          <div class="game-viewer__moves-area" style={{ width: `${movesWidth()}px` }}>
            <div class="game-viewer__game-info">
              <div class="game-viewer__game-info-row1">
                <span class="game-viewer__players">
                  {gameData()!.tags.white} vs {gameData()!.tags.black}
                </span>
                <span class="game-viewer__result">{gameData()!.tags.result}</span>
              </div>
              <div class="game-viewer__game-info-row2">
                {gameData()!.tags.event}{gameData()!.tags.event && gameData()!.tags.date ? ', ' : ''}{gameData()!.tags.date}
              </div>
            </div>
            <Show when={gameData()!.annotations?.initial_comment}>
              <div class="game-viewer__initial-comment">
                {gameData()!.annotations!.initial_comment}
              </div>
            </Show>
            <MoveList
              annotations={gameData()!.annotations}
              sans={gameData()!.sans}
              mainlineMoveCount={gameData()!.fens.length - 1}
              currentPly={currentPly()}
              currentPath={currentPath()}
              onJumpToPly={jumpToPly}
              onContextMenu={handleContextMenu}
            />
          </div>
        </div>
        <Show when={showVariationSelector() && gameData()?.annotations}>
          <VariationSelector
            moves={gameData()!.annotations!.moves}
            ply={pendingForwardPly()!}
            onSelect={selectVariation}
            onCancel={cancelVariationSelector}
          />
        </Show>
        <Show when={showInsertDialog() && pendingInsertUci()}>
          <InsertMoveDialog
            uci={pendingInsertUci()!}
            onInsertAsMainline={confirmInsertAsMainline}
            onInsertAsVariation={confirmInsertAsVariation}
            onCancel={cancelInsertDialog}
          />
        </Show>
        <Show when={contextMenu()}>
          <div
            class="game-viewer__context-menu"
            style={{ left: `${contextMenu()!.x}px`, top: `${contextMenu()!.y}px` }}
            onClick={closeContextMenu}
          >
            <div class="game-viewer__context-menu-item">Edit comment</div>
            <div class="game-viewer__context-menu-item">Add annotation</div>
            <div class="game-viewer__context-menu-item">Delete variation</div>
            <div class="game-viewer__context-menu-item">Promote to mainline</div>
          </div>
        </Show>
      </Show>
    </div>
  );
}
