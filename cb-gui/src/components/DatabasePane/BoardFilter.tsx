import { createSignal, createEffect, createMemo, onMount, onCleanup } from 'solid-js';
import { listen } from '@tauri-apps/api/event';
import { SelectField } from '../ui/SelectField';
import { CloseIcon } from '../icons';
import { Chessground } from '@lichess-org/chessground';
import type { Key } from '@lichess-org/chessground/types';
import { listBoardStates } from '../../commands';

const EMPTY_FEN = '8/8/8/8/8/8/8/8 w - - 0 1';
const INITIAL_FEN = 'rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1';

type CgApi = ReturnType<typeof Chessground>;

type PalettePiece = { color: 'white' | 'black'; role: string } | 'delete' | null;

export interface BoardFilterOutput {
  mode: 'exact' | 'mask';
  fen?: string;
  pieces?: { piece: string; color: string; square: string }[];
}

interface BoardWindow {
  label: string;
  title: string;
  fen: string;
}

interface BoardFilterProps {
  activeTab: string;
  onChange: (output: BoardFilterOutput | null) => void;
  initialBoard?: BoardFilterOutput | null;
}

function fenCastling(fen: string): { oo: boolean; ooo: boolean; ep: boolean } {
  const parts = fen.split(' ');
  const castling = parts[2] || '-';
  const ep = parts[3] || '-';
  return {
    oo: castling.includes('K') || castling.includes('k'),
    ooo: castling.includes('Q') || castling.includes('q'),
    ep: ep !== '-',
  };
}

function fenToPieceInfo(fen: string): { piece: string; color: string; square: string }[] {
  const parts = fen.split(' ');
  const ranks = parts[0].split('/');
  const pieces: { piece: string; color: string; square: string }[] = [];
  const roleMap: Record<string, string> = { p: 'pawn', n: 'knight', b: 'bishop', r: 'rook', q: 'queen', k: 'king' };
  for (let r = 0; r < 8; r++) {
    const rank = ranks[r];
    let file = 0;
    for (const ch of rank) {
      if (ch >= '1' && ch <= '8') {
        file += parseInt(ch);
      } else {
        const square = 'abcdefgh'[file] + (8 - r);
        const color = ch === ch.toUpperCase() ? 'white' : 'black';
        const piece = roleMap[ch.toLowerCase()];
        if (piece) pieces.push({ piece, color, square });
        file++;
      }
    }
  }
  return pieces;
}

export function BoardFilter(props: BoardFilterProps) {
  let boardEl!: HTMLDivElement;
  let api: CgApi | null = null;

  const [selectedPalette, setSelectedPalette] = createSignal<PalettePiece>(null);
  const [mode, setMode] = createSignal<'exact' | 'mask'>('mask');
  const [oo, setOo] = createSignal(false);
  const [ooo, setOoo] = createSignal(false);
  const [ep, setEp] = createSignal(false);
  const [boardWindows, setBoardWindows] = createSignal<BoardWindow[]>([]);
  const [selectedWindow, setSelectedWindow] = createSignal('');
  const [sourceFen, setSourceFen] = createSignal<string | null>(null);

  const selectedBoard = createMemo(
    () => boardWindows().find(w => w.label === selectedWindow()) ?? null,
  );

  createEffect(() => {
    const sw = selectedWindow();
    if (sw && !boardWindows().some(w => w.label === sw)) setSelectedWindow('');
  });

  function emitChange() {
    if (!api) return;
    const pieces = fenToPieceInfo(api.getFen());
    const hasPieces = pieces.length > 0;

    if (mode() === 'exact' && hasPieces) {
      const src = sourceFen();
      const fen = src ?? api.getFen();
      props.onChange({ mode: 'exact', fen, pieces });
    } else if (hasPieces) {
      props.onChange({ mode: 'mask', pieces });
    } else {
      props.onChange(null);
    }
  }

  function placePiece(key: Key, color: 'white' | 'black', role: string) {
    if (!api) return;
    api.setPieces(new Map([[key as Key, { color, role } as any]]));
    if (mode() === 'exact') setMode('mask');
    setSourceFen(null);
    emitChange();
  }

  function removePiece(key: Key) {
    if (!api) return;
    api.setPieces(new Map([[key as Key, undefined]]));
    if (mode() === 'exact') setMode('mask');
    setSourceFen(null);
    emitChange();
  }

  function handleSquareClick(key: Key) {
    const sel = selectedPalette();
    if (!sel) return;

    if (sel === 'delete') {
      if (api && api.state.pieces.has(key)) removePiece(key);
    } else {
      placePiece(key, sel.color, sel.role);
    }
  }

  function handleBoardClick(e: MouseEvent) {
    if (!api) return;
    const key = api.getKeyAtDomPos([e.clientX, e.clientY]);
    if (key) handleSquareClick(key as Key);
  }

  function handleRightClick(e: MouseEvent) {
    e.preventDefault();
    const sel = selectedPalette();
    if (!sel || sel === 'delete' || !api) return;
    const key = api.getKeyAtDomPos([e.clientX, e.clientY]);
    if (!key) return;
    const oppColor = sel.color === 'white' ? 'black' : 'white';
    placePiece(key, oppColor, sel.role);
  }

  function setBoardFromFen(fen: string) {
    if (!api) return;
    api.set({ fen });
    const c = fenCastling(fen);
    setOo(c.oo);
    setOoo(c.ooo);
    setEp(c.ep);
    setMode('exact');
    setSourceFen(fen);
    emitChange();
  }

  function clearBoard() {
    if (!api) return;
    api.set({ fen: EMPTY_FEN });
    setOo(false);
    setOoo(false);
    setEp(false);
    setMode('mask');
    setSelectedPalette(null);
    setSourceFen(null);
    emitChange();
  }

  function initialPosition() {
    if (!api) return;
    api.set({ fen: INITIAL_FEN });
    setOo(true);
    setOoo(true);
    setEp(false);
    setMode('exact');
    setSelectedPalette(null);
    setSourceFen(INITIAL_FEN);
    emitChange();
  }

  async function refreshBoardWindows() {
    let states: BoardWindow[] = [];
    try {
      states = await listBoardStates();
    } catch {
      states = [];
    }
    const prev = boardWindows();
    const same =
      states.length === prev.length &&
      states.every(s => prev.some(p => p.label === s.label && p.title === s.title && p.fen === s.fen));
    if (!same) setBoardWindows(states);
  }

  async function handleCopyBoard() {
    const sw = selectedWindow();
    if (!sw) return;
    const win = boardWindows().find(w => w.label === sw);
    if (!win) return;
    setBoardFromFen(win.fen);
  }

  function handlePaletteClick(piece: PalettePiece) {
    setSelectedPalette(prev => prev === piece ? null : piece);
  }

  function restoreFromOutput(output: BoardFilterOutput) {
    if (!api) return;
    if (output.mode === 'exact' && output.fen) {
      api.set({ fen: output.fen });
      const c = fenCastling(output.fen);
      setOo(c.oo);
      setOoo(c.ooo);
      setEp(c.ep);
      setMode('exact');
      setSourceFen(output.fen);
    } else if (output.mode === 'mask' && output.pieces && output.pieces.length > 0) {
      const piecesMap = new Map<Key, any>();
      for (const p of output.pieces) {
        piecesMap.set(p.square as Key, { color: p.color, role: p.piece });
      }
      api.setPieces(piecesMap);
      setMode('mask');
      setSourceFen(null);
    }
  }

  onMount(() => {
    api = Chessground(boardEl, {
      fen: EMPTY_FEN,
      orientation: 'white',
      movable: { free: true, color: 'both' },
      draggable: { enabled: true, deleteOnDropOff: true },
      selectable: { enabled: false },
      highlight: { lastMove: false, check: false },
      drawable: { enabled: false, visible: false },
      coordinates: true,
    });
    boardEl.addEventListener('contextmenu', handleRightClick);
    boardEl.addEventListener('click', handleBoardClick);
    boardEl.addEventListener('wheel', (e) => e.preventDefault(), { passive: false });

    const handleKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') setSelectedPalette(null);
    };
    window.addEventListener('keydown', handleKey);

    refreshBoardWindows();
    const unlistenBoardStates = listen('board-states-changed', () => refreshBoardWindows());

    if (props.initialBoard) {
      restoreFromOutput(props.initialBoard);
    }

    emitChange();

    onCleanup(() => {
      boardEl.removeEventListener('contextmenu', handleRightClick);
      boardEl.removeEventListener('click', handleBoardClick);
      window.removeEventListener('keydown', handleKey);
      unlistenBoardStates.then(fn => fn());
      if (api) { api.destroy(); api = null; }
    });
  });

  createEffect(() => {
    if (props.activeTab === 'board') {
      requestAnimationFrame(() => api?.redrawAll());
    }
    if (props.activeTab !== 'board') setSelectedPalette(null);
  });

  const pieces = [
    { color: 'white' as const, role: 'king', label: '♔' },
    { color: 'white' as const, role: 'queen', label: '♕' },
    { color: 'white' as const, role: 'rook', label: '♖' },
    { color: 'white' as const, role: 'bishop', label: '♗' },
    { color: 'white' as const, role: 'knight', label: '♘' },
    { color: 'white' as const, role: 'pawn', label: '♙' },
    { color: 'black' as const, role: 'king', label: '♚' },
    { color: 'black' as const, role: 'queen', label: '♛' },
    { color: 'black' as const, role: 'rook', label: '♜' },
    { color: 'black' as const, role: 'bishop', label: '♝' },
    { color: 'black' as const, role: 'knight', label: '♞' },
    { color: 'black' as const, role: 'pawn', label: '♟' },
  ];

  return (
    <div class="board-filter" classList={{ 'board-filter--palette-active': selectedPalette() !== null }}>
      <div class="board-filter__mode-indicator" classList={{
        'board-filter__mode-indicator--exact': mode() === 'exact',
        'board-filter__mode-indicator--mask': mode() !== 'exact',
      }}>
        {mode() === 'exact' ? 'Exact Position Search' : 'Mask Search'}
      </div>

      <div class="board-filter__board" ref={boardEl} />

      <div class="board-filter__palette">
        <div class="board-filter__palette-row">
          <span class="board-filter__palette-label">White</span>
          {pieces.slice(0, 6).map(p => {
            const sel = selectedPalette();
            const isSel = sel !== null && sel !== 'delete' && sel.color === p.color && sel.role === p.role;
            return (
              <button
                class="board-filter__palette-piece"
                classList={{ 'board-filter__palette-piece--selected': isSel }}
                onClick={() => handlePaletteClick({ color: p.color, role: p.role })}
              >{p.label}</button>
            );
          })}
        </div>
        <div class="board-filter__palette-row">
          <span class="board-filter__palette-label">Black</span>
          {pieces.slice(6).map(p => {
            const sel = selectedPalette();
            const isSel = sel !== null && sel !== 'delete' && sel.color === p.color && sel.role === p.role;
            return (
              <button
                class="board-filter__palette-piece board-filter__palette-piece--black"
                classList={{ 'board-filter__palette-piece--selected': isSel }}
                onClick={() => handlePaletteClick({ color: p.color, role: p.role })}
              >{p.label}</button>
            );
          })}
          <span class="board-filter__palette-spacer" />
          <span class="board-filter__palette-label">Tool</span>
          <button
            class="board-filter__palette-piece board-filter__palette-tool"
            classList={{ 'board-filter__palette-piece--selected': selectedPalette() === 'delete' }}
            onClick={() => handlePaletteClick('delete')}
          ><CloseIcon size={16} /></button>
        </div>
      </div>

      <div class="board-filter__options">
        <label class="filter-dialog__checkbox-label">
          <input type="checkbox" checked={oo()} onChange={e => { setOo(e.currentTarget.checked); if (mode() === 'exact') setMode('mask'); emitChange(); }} />
          O-O
        </label>
        <label class="filter-dialog__checkbox-label">
          <input type="checkbox" checked={ooo()} onChange={e => { setOoo(e.currentTarget.checked); if (mode() === 'exact') setMode('mask'); emitChange(); }} />
          O-O-O
        </label>
        <label class="filter-dialog__checkbox-label">
          <input type="checkbox" checked={ep()} onChange={e => { setEp(e.currentTarget.checked); if (mode() === 'exact') setMode('mask'); emitChange(); }} />
          En passant
        </label>
      </div>

      <div class="board-filter__copy">
        <SelectField<BoardWindow>
          options={boardWindows().filter(w => w.label.startsWith('game-'))}
          optionValue={w => w.label}
          optionTextValue={w => w.title}
          optionLabel={w => w.title}
          placeholder="-- Select board --"
          value={selectedBoard()}
          onChange={b => setSelectedWindow(b ? b.label : '')}
          ariaLabel="Select board"
        />
        <button
          class="filter-dialog__button"
          disabled={!selectedWindow()}
          onClick={handleCopyBoard}
        >Copy Board</button>
      </div>

      <div class="board-filter__actions">
        <button class="filter-dialog__button" onClick={clearBoard}>Clear Board</button>
        <button class="filter-dialog__button" onClick={initialPosition}>Initial Position</button>
      </div>
    </div>
  );
}
