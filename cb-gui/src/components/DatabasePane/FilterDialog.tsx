import { createSignal, onMount, onCleanup } from 'solid-js';
import { Root as TabsRoot, List as TabsList, Trigger as TabsTrigger, Content as TabsContent } from '@kobalte/core/tabs';
import { TextField } from '@kobalte/core/text-field';
import { Chessboard } from '../GameViewer/Chessboard';
import type { GameFilter } from '../../types';
import './FilterDialog.css';

interface FilterFormState {
  player: string;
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
  initialFilter?: GameFilter;
}

function emptyState(): FilterFormState {
  return {
    player: '',
    white: '',
    black: '',
    ignoreColors: false,
    whiteMinElo: '',
    whiteMaxElo: '',
    blackMinElo: '',
    blackMaxElo: '',
    minRatingDiff: '',
    maxRatingDiff: '',
    event: '',
    round: '',
    dateFrom: '',
    dateTo: '',
    result10: false,
    result01: false,
    resultDraw: false,
    resultAny: false,
    minMoves: '',
    maxMoves: '',
  };
}

function filterNum(v: string) {
  return v.replace(/[^0-9]/g, '');
}

export function FilterDialog(props: FilterDialogProps) {
  const [state, setState] = createSignal<FilterFormState>(emptyState());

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
        <TabsRoot defaultValue="metadata">
          <TabsList class="filter-dialog__tab-list">
            <TabsTrigger class="filter-dialog__tab-trigger" value="metadata">Metadata</TabsTrigger>
            <TabsTrigger class="filter-dialog__tab-trigger" value="board">Board</TabsTrigger>
          </TabsList>
          <TabsContent value="metadata">
            <div class="filter-dialog__body">
              <div class="filter-dialog__field-group">
                <div class="filter-dialog__field-group-title">Player</div>
                <div class="filter-dialog__row">
                  <div class="filter-dialog__field">
                    <label class="filter-dialog__label">Player</label>
                    <TextField class="filter-dialog__text-field" value={s().player} onChange={(v) => patch({ player: v })}>
                      <TextField.Input class="filter-dialog__input" placeholder="Any" />
                    </TextField>
                  </div>
                </div>
                <div class="filter-dialog__row">
                  <div class="filter-dialog__field">
                    <label class="filter-dialog__label">White</label>
                    <TextField class="filter-dialog__text-field" value={s().white} onChange={(v) => patch({ white: v })}>
                      <TextField.Input class="filter-dialog__input" placeholder="Any" />
                    </TextField>
                  </div>
                  <div class="filter-dialog__field">
                    <label class="filter-dialog__label">Black</label>
                    <TextField class="filter-dialog__text-field" value={s().black} onChange={(v) => patch({ black: v })}>
                      <TextField.Input class="filter-dialog__input" placeholder="Any" />
                    </TextField>
                  </div>
                  <div class="filter-dialog__field--fixed">
                    <label class="filter-dialog__checkbox-label">
                      <input
                        type="checkbox"
                        checked={s().ignoreColors}
                        onChange={(e) => patch({ ignoreColors: e.currentTarget.checked })}
                      />
                      Ignore colors
                    </label>
                  </div>
                </div>
              </div>

              <div class="filter-dialog__field-group">
                <div class="filter-dialog__field-group-title">Rating</div>
                <div class="filter-dialog__row">
                  <div class="filter-dialog__field">
                    <label class="filter-dialog__label">White Elo</label>
                    <div class="filter-dialog__row">
                      <TextField class="filter-dialog__text-field" value={s().whiteMinElo} onChange={(v) => patch({ whiteMinElo: filterNum(v) })}>
                        <TextField.Input class="filter-dialog__input filter-dialog__input--numeric" placeholder="Min" />
                      </TextField>
                      <span class="filter-dialog__range-indicator">-</span>
                      <TextField class="filter-dialog__text-field" value={s().whiteMaxElo} onChange={(v) => patch({ whiteMaxElo: filterNum(v) })}>
                        <TextField.Input class="filter-dialog__input filter-dialog__input--numeric" placeholder="Max" />
                      </TextField>
                    </div>
                  </div>
                  <div class="filter-dialog__field">
                    <label class="filter-dialog__label">Black Elo</label>
                    <div class="filter-dialog__row">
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
                  <div class="filter-dialog__field">
                    <label class="filter-dialog__label">Rating diff</label>
                    <div class="filter-dialog__row">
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
                    <label class="filter-dialog__label">Round</label>
                    <TextField class="filter-dialog__text-field" value={s().round} onChange={(v) => patch({ round: v })}>
                      <TextField.Input class="filter-dialog__input" placeholder="Any" />
                    </TextField>
                  </div>
                </div>
              </div>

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
          <TabsContent value="board">
            <div class="filter-dialog__board">
              <Chessboard
                fen="rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1"
                turnColor="white"
                isCheck={false}
                lastMove={null}
                legalMoves={{}}
                onUserMove={() => {}}
              />
            </div>
          </TabsContent>
        </TabsRoot>
        <div class="filter-dialog__footer">
          <button class="filter-dialog__button" onClick={props.onClose}>Cancel</button>
          <button class="filter-dialog__button filter-dialog__button--primary" onClick={props.onClose}>Apply</button>
        </div>
      </div>
    </div>
  );
}
