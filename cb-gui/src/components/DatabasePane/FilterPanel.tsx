import { createSignal, createEffect, onCleanup } from 'solid-js';
import { Button } from '@kobalte/core/button';
import { TextField } from '@kobalte/core/text-field';
import type { GameFilter } from '../../types';
import './FilterPanel.css';

interface FilterPanelProps {
  onChange: (filter: GameFilter) => void;
  onClose: () => void;
  resultCount: number;
  totalCount: number;
}

function emptyFilter(): GameFilter {
  return {};
}

export function FilterPanel(props: FilterPanelProps) {
  const [player, setPlayer] = createSignal('');
  const [white, setWhite] = createSignal('');
  const [black, setBlack] = createSignal('');
  const [minElo, setMinElo] = createSignal('');
  const [maxElo, setMaxElo] = createSignal('');
  const [event_, setEvent] = createSignal('');
  const [result, setResult] = createSignal('');
  const [yearFrom, setYearFrom] = createSignal('');
  const [yearTo, setYearTo] = createSignal('');

  const buildFilter = (): GameFilter => {
    const f: GameFilter = {};
    if (player()) f.player = player();
    if (white()) f.white = white();
    if (black()) f.black = black();
    if (minElo()) f.minElo = Number(minElo());
    if (maxElo()) f.maxElo = Number(maxElo());
    if (event_()) f.event = event_();
    if (result()) f.result = result();
    if (yearFrom()) f.yearFrom = Number(yearFrom());
    if (yearTo()) f.yearTo = Number(yearTo());
    return f;
  };

  createEffect(() => {
    buildFilter();
    const timer = setTimeout(() => props.onChange(buildFilter()), 200);
    onCleanup(() => clearTimeout(timer));
  });

  const handleClear = () => {
    setPlayer('');
    setWhite('');
    setBlack('');
    setMinElo('');
    setMaxElo('');
    setEvent('');
    setResult('');
    setYearFrom('');
    setYearTo('');
    props.onChange(emptyFilter());
  };

  const filterNum = (v: string, setter: (v: string) => void) => {
    setter(v.replace(/[^0-9]/g, ''));
  };

  return (
    <div class="filter-panel">
      <div class="filter-panel__row">
        <div class="filter-panel__field">
          <label class="filter-panel__label">Player</label>
          <TextField class="filter-panel__text-field" value={player()} onChange={setPlayer}>
            <TextField.Input class="filter-panel__input" placeholder="Any" />
          </TextField>
        </div>
        <div class="filter-panel__field">
          <label class="filter-panel__label">White</label>
          <TextField class="filter-panel__text-field" value={white()} onChange={setWhite}>
            <TextField.Input class="filter-panel__input" placeholder="Any" />
          </TextField>
        </div>
        <div class="filter-panel__field">
          <label class="filter-panel__label">Black</label>
          <TextField class="filter-panel__text-field" value={black()} onChange={setBlack}>
            <TextField.Input class="filter-panel__input" placeholder="Any" />
          </TextField>
        </div>
        <div class="filter-panel__field">
          <label class="filter-panel__label">Min Elo</label>
          <TextField class="filter-panel__text-field" value={minElo()} onChange={(v) => filterNum(v, setMinElo)}>
            <TextField.Input class="filter-panel__input" placeholder="-" />
          </TextField>
        </div>
        <div class="filter-panel__field">
          <label class="filter-panel__label">Max Elo</label>
          <TextField class="filter-panel__text-field" value={maxElo()} onChange={(v) => filterNum(v, setMaxElo)}>
            <TextField.Input class="filter-panel__input" placeholder="-" />
          </TextField>
        </div>
      </div>
      <div class="filter-panel__row">
        <div class="filter-panel__field">
          <label class="filter-panel__label">Event</label>
          <TextField class="filter-panel__text-field" value={event_()} onChange={setEvent}>
            <TextField.Input class="filter-panel__input" placeholder="Any" />
          </TextField>
        </div>
        <div class="filter-panel__field">
          <label class="filter-panel__label">Result</label>
          <select
            class="filter-panel__select"
            value={result()}
            onChange={(e) => setResult(e.currentTarget.value)}
          >
            <option value="">Any</option>
            <option value="1-0">1-0</option>
            <option value="0-1">0-1</option>
            <option value="1/2-1/2">1/2-1/2</option>
            <option value="*">*</option>
          </select>
        </div>
        <div class="filter-panel__field">
          <label class="filter-panel__label">Year From</label>
          <TextField class="filter-panel__text-field" value={yearFrom()} onChange={(v) => filterNum(v, setYearFrom)}>
            <TextField.Input class="filter-panel__input" placeholder="-" />
          </TextField>
        </div>
        <div class="filter-panel__field">
          <label class="filter-panel__label">Year To</label>
          <TextField class="filter-panel__text-field" value={yearTo()} onChange={(v) => filterNum(v, setYearTo)}>
            <TextField.Input class="filter-panel__input" placeholder="-" />
          </TextField>
        </div>
        <div class="filter-panel__actions">
          <Button class="filter-panel__clear" onClick={handleClear}>Clear</Button>
          <Button class="filter-panel__close" onClick={props.onClose}>X</Button>
        </div>
      </div>
      <div class="filter-panel__count">
        Showing {props.resultCount.toLocaleString()} of {props.totalCount.toLocaleString()} games
      </div>
    </div>
  );
}
