import { createSignal, createEffect, onMount, onCleanup } from 'solid-js';
import { Root as TabsRoot, List as TabsList, Trigger as TabsTrigger, Content as TabsContent } from '@kobalte/core/tabs';
import { TextField } from '@kobalte/core/text-field';
import { BoardFilter } from './BoardFilter';
import type { GameFilter } from '../../types';
import type { BoardFilterOutput } from './BoardFilter';
import './FilterDialog.css';

interface FilterFormState {
  white: string;
  black: string;
  ignoreColors: boolean;
  whiteMinElo: string;
  whiteMaxElo: string;
  blackMinElo: string;
  blackMaxElo: string;
  minRatingDiff: string;
  maxRatingDiff: string;
  event: string;
  site: string;
  round: string;
  dateFrom: string;
  dateTo: string;
  result10: boolean;
  result01: boolean;
  resultDraw: boolean;
  resultAny: boolean;
  minMoves: string;
  maxMoves: string;
}

interface FilterDialogProps {
  onClose: () => void;
  onApply: (filter: GameFilter) => void;
  initialFilter?: GameFilter;
}

function emptyState(): FilterFormState {
  return {
    white: '', black: '', ignoreColors: false,
    whiteMinElo: '', whiteMaxElo: '', blackMinElo: '', blackMaxElo: '',
    minRatingDiff: '', maxRatingDiff: '',
    event: '', site: '', round: '',
    dateFrom: '', dateTo: '',
    result10: false, result01: false, resultDraw: false, resultAny: false,
    minMoves: '', maxMoves: '',
  };
}

function stateFromFilter(f: GameFilter): FilterFormState {
  const player = f.player ?? '';
  return {
    white: player || (f.white ?? ''),
    black: player || (f.black ?? ''),
    ignoreColors: (f.ignoreColors ?? false) || player !== '',
    whiteMinElo: f.whiteMinElo?.toString() ?? '',
    whiteMaxElo: f.whiteMaxElo?.toString() ?? '',
    blackMinElo: f.blackMinElo?.toString() ?? '',
    blackMaxElo: f.blackMaxElo?.toString() ?? '',
    minRatingDiff: f.minRatingDiff?.toString() ?? '',
    maxRatingDiff: f.maxRatingDiff?.toString() ?? '',
    event: f.event ?? '',
    site: f.site ?? '',
    round: f.round ?? '',
    dateFrom: f.dateFrom ?? '',
    dateTo: f.dateTo ?? '',
    result10: (f.results ?? []).includes('1-0'),
    result01: (f.results ?? []).includes('0-1'),
    resultDraw: (f.results ?? []).includes('1/2-1/2'),
    resultAny: (f.results ?? []).includes('*'),
    minMoves: f.minMoves?.toString() ?? '',
    maxMoves: f.maxMoves?.toString() ?? '',
  };
}

function buildFilter(state: FilterFormState, boardOutput: BoardFilterOutput | null): GameFilter {
  const filter: GameFilter = {};
  if (state.white) filter.white = state.white;
  if (state.black) filter.black = state.black;
  filter.ignoreColors = state.ignoreColors;
  const wm = parseInt(state.whiteMinElo);
  if (!isNaN(wm)) filter.whiteMinElo = wm;
  const wx = parseInt(state.whiteMaxElo);
  if (!isNaN(wx)) filter.whiteMaxElo = wx;
  const bm = parseInt(state.blackMinElo);
  if (!isNaN(bm)) filter.blackMinElo = bm;
  const bx = parseInt(state.blackMaxElo);
  if (!isNaN(bx)) filter.blackMaxElo = bx;
  const rdm = parseInt(state.minRatingDiff);
  if (!isNaN(rdm)) filter.minRatingDiff = rdm;
  const rdx = parseInt(state.maxRatingDiff);
  if (!isNaN(rdx)) filter.maxRatingDiff = rdx;
  if (state.event) filter.event = state.event;
  if (state.site) filter.site = state.site;
  if (state.round) filter.round = state.round;
  if (state.dateFrom) filter.dateFrom = state.dateFrom;
  if (state.dateTo) filter.dateTo = state.dateTo;
  const results: string[] = [];
  if (state.result10) results.push('1-0');
  if (state.result01) results.push('0-1');
  if (state.resultDraw) results.push('1/2-1/2');
  if (state.resultAny) results.push('*');
  if (results.length > 0) filter.results = results;
  const mm = parseInt(state.minMoves);
  if (!isNaN(mm)) filter.minMoves = mm;
  const mx = parseInt(state.maxMoves);
  if (!isNaN(mx)) filter.maxMoves = mx;
  if (boardOutput) {
    filter.boardMode = boardOutput.mode;
    if (boardOutput.mode === 'exact' && boardOutput.fen) {
      filter.boardFen = boardOutput.fen;
    } else if (boardOutput.mode === 'mask' && boardOutput.pieces && boardOutput.pieces.length > 0) {
      filter.boardPieces = boardOutput.pieces;
    }
  }
  return filter;
}

function getInitialBoardOutput(f?: GameFilter): BoardFilterOutput | null {
  if (!f) return null;
  if (f.boardMode === 'exact' && f.boardFen) {
    return { mode: 'exact', fen: f.boardFen };
  }
  if (f.boardMode === 'mask' && f.boardPieces && f.boardPieces.length > 0) {
    return { mode: 'mask', pieces: f.boardPieces };
  }
  return null;
}

function filterNum(v: string) {
  return v.replace(/[^0-9]/g, '');
}

export function FilterDialog(props: FilterDialogProps) {
  const [state, setState] = createSignal<FilterFormState>(
    props.initialFilter ? stateFromFilter(props.initialFilter) : emptyState()
  );
  const [activeTab, setActiveTab] = createSignal('metadata');
  const [boardOutput, setBoardOutput] = createSignal<BoardFilterOutput | null>(
    getInitialBoardOutput(props.initialFilter)
  );

  createEffect(() => {
    if (props.initialFilter) {
      setState(stateFromFilter(props.initialFilter));
      setBoardOutput(getInitialBoardOutput(props.initialFilter));
    }
  });

  const initialBoardOutput = () => getInitialBoardOutput(props.initialFilter);

  const patch = (partial: Partial<FilterFormState>) => {
    setState((prev) => ({ ...prev, ...partial }));
  };

  function handleKeyDown(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.preventDefault();
      props.onClose();
    }
  }

  onMount(() => {
    window.addEventListener('keydown', handleKeyDown);
    onCleanup(() => window.removeEventListener('keydown', handleKeyDown));
  });

  const s = () => state();

  return (
    <div class="filter-dialog__overlay" onClick={props.onClose}>
      <div class="filter-dialog" onClick={(e) => e.stopPropagation()}>
        <TabsRoot class="filter-dialog__tabs-root" defaultValue="metadata" onChange={setActiveTab}>
          <TabsList class="filter-dialog__tab-list">
            <TabsTrigger class="filter-dialog__tab-trigger" value="metadata">Metadata</TabsTrigger>
            <TabsTrigger class="filter-dialog__tab-trigger" value="board">Board</TabsTrigger>
          </TabsList>
          <TabsContent value="metadata" class="filter-dialog__tab-content">
            <div class="filter-dialog__body">
              {/* Player + Rating merged section */}
              <div class="filter-dialog__field-group">
                <div class="filter-dialog__field-group-title">Player</div>
                <div class="filter-dialog__player-row">
                  <div class="filter-dialog__field filter-dialog__field--player-name">
                    <label class="filter-dialog__label">White</label>
                    <TextField class="filter-dialog__text-field" value={s().white} onChange={(v) => patch({ white: v })}>
                      <TextField.Input class="filter-dialog__input" placeholder="Any" />
                    </TextField>
                  </div>
                  <div class="filter-dialog__field filter-dialog__field--player-rating">
                    <label class="filter-dialog__label">White Rating</label>
                    <div class="filter-dialog__row filter-dialog__row--numeric-range">
                      <TextField class="filter-dialog__text-field" value={s().whiteMinElo} onChange={(v) => patch({ whiteMinElo: filterNum(v) })}>
                        <TextField.Input class="filter-dialog__input filter-dialog__input--numeric" placeholder="Min" />
                      </TextField>
                      <span class="filter-dialog__range-indicator">-</span>
                      <TextField class="filter-dialog__text-field" value={s().whiteMaxElo} onChange={(v) => patch({ whiteMaxElo: filterNum(v) })}>
                        <TextField.Input class="filter-dialog__input filter-dialog__input--numeric" placeholder="Max" />
                      </TextField>
                    </div>
                  </div>
                </div>
                <div class="filter-dialog__player-row">
                  <div class="filter-dialog__field filter-dialog__field--player-name">
                    <label class="filter-dialog__label">Black</label>
                    <TextField class="filter-dialog__text-field" value={s().black} onChange={(v) => patch({ black: v })}>
                      <TextField.Input class="filter-dialog__input" placeholder="Any" />
                    </TextField>
                  </div>
                  <div class="filter-dialog__field filter-dialog__field--player-rating">
                    <label class="filter-dialog__label">Black Rating</label>
                    <div class="filter-dialog__row filter-dialog__row--numeric-range">
                      <TextField class="filter-dialog__text-field" value={s().blackMinElo} onChange={(v) => patch({ blackMinElo: filterNum(v) })}>
                        <TextField.Input class="filter-dialog__input filter-dialog__input--numeric" placeholder="Min" />
                      </TextField>
                      <span class="filter-dialog__range-indicator">-</span>
                      <TextField class="filter-dialog__text-field" value={s().blackMaxElo} onChange={(v) => patch({ blackMaxElo: filterNum(v) })}>
                        <TextField.Input class="filter-dialog__input filter-dialog__input--numeric" placeholder="Max" />
                      </TextField>
                    </div>
                  </div>
                </div>
                <div class="filter-dialog__row">
                  <label class="filter-dialog__checkbox-label">
                    <input
                      type="checkbox"
                      checked={s().ignoreColors}
                      onChange={(e) => patch({ ignoreColors: e.currentTarget.checked })}
                    />
                    Ignore colors
                  </label>
                </div>
                <div class="filter-dialog__player-row">
                  <div class="filter-dialog__field filter-dialog__field--player-name">
                    <label class="filter-dialog__label">Rating Diff</label>
                  </div>
                  <div class="filter-dialog__field filter-dialog__field--player-rating">
                    <div class="filter-dialog__row filter-dialog__row--numeric-range">
                      <TextField class="filter-dialog__text-field" value={s().minRatingDiff} onChange={(v) => patch({ minRatingDiff: filterNum(v) })}>
                        <TextField.Input class="filter-dialog__input filter-dialog__input--numeric" placeholder="Min" />
                      </TextField>
                      <span class="filter-dialog__range-indicator">-</span>
                      <TextField class="filter-dialog__text-field" value={s().maxRatingDiff} onChange={(v) => patch({ maxRatingDiff: filterNum(v) })}>
                        <TextField.Input class="filter-dialog__input filter-dialog__input--numeric" placeholder="Max" />
                      </TextField>
                    </div>
                  </div>
                </div>
              </div>

              {/* Event section */}
              <div class="filter-dialog__field-group">
                <div class="filter-dialog__field-group-title">Event</div>
                <div class="filter-dialog__row">
                  <div class="filter-dialog__field">
                    <label class="filter-dialog__label">Event</label>
                    <TextField class="filter-dialog__text-field" value={s().event} onChange={(v) => patch({ event: v })}>
                      <TextField.Input class="filter-dialog__input" placeholder="Any" />
                    </TextField>
                  </div>
                  <div class="filter-dialog__field">
                    <label class="filter-dialog__label">Site</label>
                    <TextField class="filter-dialog__text-field" value={s().site} onChange={(v) => patch({ site: v })}>
                      <TextField.Input class="filter-dialog__input" placeholder="Any" />
                    </TextField>
                  </div>
                  <div class="filter-dialog__field">
                    <label class="filter-dialog__label">Round</label>
                    <TextField class="filter-dialog__text-field" value={s().round} onChange={(v) => patch({ round: v })}>
                      <TextField.Input class="filter-dialog__input" placeholder="Any" />
                    </TextField>
                  </div>
                </div>
              </div>

              {/* Date section */}
              <div class="filter-dialog__field-group">
                <div class="filter-dialog__field-group-title">Date</div>
                <div class="filter-dialog__row">
                  <div class="filter-dialog__field">
                    <label class="filter-dialog__label">From</label>
                    <input
                      class="filter-dialog__input"
                      type="date"
                      value={s().dateFrom}
                      onChange={(e) => patch({ dateFrom: e.currentTarget.value })}
                    />
                  </div>
                  <div class="filter-dialog__field">
                    <label class="filter-dialog__label">To</label>
                    <input
                      class="filter-dialog__input"
                      type="date"
                      value={s().dateTo}
                      onChange={(e) => patch({ dateTo: e.currentTarget.value })}
                    />
                  </div>
                  <div class="filter-dialog__field--fixed">
                    <label class="filter-dialog__label">&nbsp;</label>
                    <button
                      class="filter-dialog__clear-btn"
                      onClick={() => patch({ dateFrom: '', dateTo: '' })}
                    >
                      Clear
                    </button>
                  </div>
                </div>
              </div>

              {/* Result section */}
              <div class="filter-dialog__field-group">
                <div class="filter-dialog__field-group-title">Result</div>
                <div class="filter-dialog__checkbox-row">
                  <label class="filter-dialog__checkbox-label">
                    <input
                      type="checkbox"
                      checked={s().result10}
                      onChange={(e) => patch({ result10: e.currentTarget.checked })}
                    />
                    1-0
                  </label>
                  <label class="filter-dialog__checkbox-label">
                    <input
                      type="checkbox"
                      checked={s().result01}
                      onChange={(e) => patch({ result01: e.currentTarget.checked })}
                    />
                    0-1
                  </label>
                  <label class="filter-dialog__checkbox-label">
                    <input
                      type="checkbox"
                      checked={s().resultDraw}
                      onChange={(e) => patch({ resultDraw: e.currentTarget.checked })}
                    />
                    1/2-1/2
                  </label>
                  <label class="filter-dialog__checkbox-label">
                    <input
                      type="checkbox"
                      checked={s().resultAny}
                      onChange={(e) => patch({ resultAny: e.currentTarget.checked })}
                    />
                    *
                  </label>
                </div>
              </div>

              {/* Game Length section */}
              <div class="filter-dialog__field-group">
                <div class="filter-dialog__field-group-title">Game Length</div>
                <div class="filter-dialog__row">
                  <div class="filter-dialog__field">
                    <label class="filter-dialog__label">Moves</label>
                    <div class="filter-dialog__row">
                      <TextField class="filter-dialog__text-field" value={s().minMoves} onChange={(v) => patch({ minMoves: filterNum(v) })}>
                        <TextField.Input class="filter-dialog__input filter-dialog__input--numeric" placeholder="Min" />
                      </TextField>
                      <span class="filter-dialog__range-indicator">-</span>
                      <TextField class="filter-dialog__text-field" value={s().maxMoves} onChange={(v) => patch({ maxMoves: filterNum(v) })}>
                        <TextField.Input class="filter-dialog__input filter-dialog__input--numeric" placeholder="Max" />
                      </TextField>
                    </div>
                  </div>
                </div>
              </div>
            </div>
          </TabsContent>
          <TabsContent value="board" class="filter-dialog__tab-content">
            <BoardFilter
              activeTab={activeTab()}
              initialBoard={initialBoardOutput()}
              onChange={setBoardOutput}
            />
          </TabsContent>
        </TabsRoot>
        <div class="filter-dialog__footer">
          <button class="filter-dialog__button" onClick={props.onClose}>Cancel</button>
          <button class="filter-dialog__button filter-dialog__button--primary" onClick={() => { props.onApply(buildFilter(s(), boardOutput())); props.onClose(); }}>Apply</button>
        </div>
      </div>
    </div>
  );
}
