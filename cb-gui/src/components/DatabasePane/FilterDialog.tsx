import { createSignal, createEffect, Show } from 'solid-js';
import { BoardFilter } from './BoardFilter';
import { Modal } from '../ui/Modal';
import { Button } from '../ui/Button';
import { FormField } from '../ui/FormField';
import { MinMaxField } from '../ui/MinMaxField';
import { TabsBar } from '../ui/TabsBar';
import type { GameFilter } from '../../types';
import { GAME_RESULTS } from '../../types';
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
    result10: (f.results ?? []).includes(GAME_RESULTS[0]),
    result01: (f.results ?? []).includes(GAME_RESULTS[1]),
    resultDraw: (f.results ?? []).includes(GAME_RESULTS[2]),
    resultAny: (f.results ?? []).includes(GAME_RESULTS[3]),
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
  if (state.result10) results.push(GAME_RESULTS[0]);
  if (state.result01) results.push(GAME_RESULTS[1]);
  if (state.resultDraw) results.push(GAME_RESULTS[2]);
  if (state.resultAny) results.push(GAME_RESULTS[3]);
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

  const s = () => state();

  return (
    <Modal onClose={props.onClose} wide class="filter-dialog" ariaLabel="Filter games">
      <TabsBar
        value={activeTab()}
        onChange={setActiveTab}
        tabs={[
          { id: 'metadata', label: 'Metadata' },
          { id: 'board', label: 'Board' },
        ]}
      />
      <Show when={activeTab() === 'metadata'}>
        <div class="dialog__body">
            <div class="filter-dialog__field-group">
              <div class="filter-dialog__field-group-title">Player</div>
              <div class="filter-dialog__player-row">
                <FormField label="White" class="filter-dialog__field--player-name">
                  <input class="text-input" placeholder="Any" value={s().white} onInput={(e) => patch({ white: e.currentTarget.value })} />
                </FormField>
                <FormField label="White Rating" class="filter-dialog__field--player-rating">
                  <MinMaxField
                    min={s().whiteMinElo}
                    max={s().whiteMaxElo}
                    minPlaceholder="Min"
                    maxPlaceholder="Max"
                    onMinChange={(v) => patch({ whiteMinElo: filterNum(v) })}
                    onMaxChange={(v) => patch({ whiteMaxElo: filterNum(v) })}
                  />
                </FormField>
              </div>
              <div class="filter-dialog__player-row">
                <FormField label="Black" class="filter-dialog__field--player-name">
                  <input class="text-input" placeholder="Any" value={s().black} onInput={(e) => patch({ black: e.currentTarget.value })} />
                </FormField>
                <FormField label="Black Rating" class="filter-dialog__field--player-rating">
                  <MinMaxField
                    min={s().blackMinElo}
                    max={s().blackMaxElo}
                    minPlaceholder="Min"
                    maxPlaceholder="Max"
                    onMinChange={(v) => patch({ blackMinElo: filterNum(v) })}
                    onMaxChange={(v) => patch({ blackMaxElo: filterNum(v) })}
                  />
                </FormField>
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
                <FormField label="Rating Diff" class="filter-dialog__field--player-name" />
                <FormField label="&nbsp;" class="filter-dialog__field--player-rating">
                  <MinMaxField
                    min={s().minRatingDiff}
                    max={s().maxRatingDiff}
                    minPlaceholder="Min"
                    maxPlaceholder="Max"
                    onMinChange={(v) => patch({ minRatingDiff: filterNum(v) })}
                    onMaxChange={(v) => patch({ maxRatingDiff: filterNum(v) })}
                  />
                </FormField>
              </div>
            </div>

            <div class="filter-dialog__field-group">
              <div class="filter-dialog__field-group-title">Event</div>
              <div class="form-row">
                <FormField label="Event">
                  <input class="text-input" placeholder="Any" value={s().event} onInput={(e) => patch({ event: e.currentTarget.value })} />
                </FormField>
                <FormField label="Site">
                  <input class="text-input" placeholder="Any" value={s().site} onInput={(e) => patch({ site: e.currentTarget.value })} />
                </FormField>
                <FormField label="Round">
                  <input class="text-input" placeholder="Any" value={s().round} onInput={(e) => patch({ round: e.currentTarget.value })} />
                </FormField>
              </div>
            </div>

            <div class="filter-dialog__field-group">
              <div class="filter-dialog__field-group-title">Date</div>
              <div class="form-row">
                <FormField label="From">
                  <input class="text-input" type="date" value={s().dateFrom} onChange={(e) => patch({ dateFrom: e.currentTarget.value })} />
                </FormField>
                <FormField label="To">
                  <input class="text-input" type="date" value={s().dateTo} onChange={(e) => patch({ dateTo: e.currentTarget.value })} />
                </FormField>
                <div class="form-field form-field--fixed">
                  <label class="form-field__label">&nbsp;</label>
                  <button
                    class="filter-dialog__clear-btn"
                    onClick={() => patch({ dateFrom: '', dateTo: '' })}
                  >
                    Clear
                  </button>
                </div>
              </div>
            </div>

            <div class="filter-dialog__field-group">
              <div class="filter-dialog__field-group-title">Result</div>
              <div class="filter-dialog__checkbox-row">
                <label class="filter-dialog__checkbox-label">
                  <input
                    type="checkbox"
                    checked={s().result10}
                    onChange={(e) => patch({ result10: e.currentTarget.checked })}
                  />
                  {GAME_RESULTS[0]}
                </label>
                <label class="filter-dialog__checkbox-label">
                  <input
                    type="checkbox"
                    checked={s().result01}
                    onChange={(e) => patch({ result01: e.currentTarget.checked })}
                  />
                  {GAME_RESULTS[1]}
                </label>
                <label class="filter-dialog__checkbox-label">
                  <input
                    type="checkbox"
                    checked={s().resultDraw}
                    onChange={(e) => patch({ resultDraw: e.currentTarget.checked })}
                  />
                  {GAME_RESULTS[2]}
                </label>
                <label class="filter-dialog__checkbox-label">
                  <input
                    type="checkbox"
                    checked={s().resultAny}
                    onChange={(e) => patch({ resultAny: e.currentTarget.checked })}
                  />
                  {GAME_RESULTS[3]}
                </label>
              </div>
            </div>

            <div class="filter-dialog__field-group">
              <div class="filter-dialog__field-group-title">Game Length</div>
              <div class="form-row">
                <FormField label="Moves">
                  <MinMaxField
                    min={s().minMoves}
                    max={s().maxMoves}
                    minPlaceholder="Min"
                    maxPlaceholder="Max"
                    onMinChange={(v) => patch({ minMoves: filterNum(v) })}
                    onMaxChange={(v) => patch({ maxMoves: filterNum(v) })}
                  />
                </FormField>
              </div>
            </div>
          </div>
        </Show>
        <Show when={activeTab() === 'board'}>
          <BoardFilter
            activeTab={activeTab()}
            initialBoard={initialBoardOutput()}
            onChange={setBoardOutput}
          />
        </Show>
        <div class="dialog__footer">
        <Button variant="cancel" onClick={props.onClose}>Cancel</Button>
        <Button variant="primary" onClick={() => { props.onApply(buildFilter(s(), boardOutput())); props.onClose(); }}>Apply</Button>
      </div>
    </Modal>
  );
}
