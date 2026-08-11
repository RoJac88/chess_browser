import { createSignal, onMount, onCleanup, Show } from 'solid-js';
import type { GameTagsView } from '../../types';
import { extractError } from '../../commands';
import { StatusMessage } from '../ui/StatusMessage';
import { SelectField } from '../ui/SelectField';
import './SaveGameDialog.css';

interface SaveGameDialogProps {
  dbPath: string;
  gameId: number;
  tags: GameTagsView;
  isNew?: boolean;
  onSave: (tags: GameTagsView) => Promise<void>;
  onSaved: (tags: GameTagsView) => void;
  onCancel: () => void;
}

function parseDate(d: string): [string, string, string] {
  const m = d.match(/^(\d{4}|\?{4})\.(\d{2}|\?{2})\.(\d{2}|\?{2})/);
  if (!m) return ['', '', ''];
  return [
    m[1] === '????' ? '' : m[1],
    m[2] === '??' ? '' : m[2],
    m[3] === '??' ? '' : m[3],
  ];
}

function eloText(elo: number | null): string {
  return elo === null ? '' : String(elo);
}

export function SaveGameDialog(props: SaveGameDialogProps) {
  const [white, setWhite] = createSignal(props.tags.white);
  const [black, setBlack] = createSignal(props.tags.black);
  const [whiteElo, setWhiteElo] = createSignal(eloText(props.tags.white_elo));
  const [blackElo, setBlackElo] = createSignal(eloText(props.tags.black_elo));
  const [event, setEvent] = createSignal(props.tags.event);
  const [site, setSite] = createSignal(props.tags.site);
  const [round, setRound] = createSignal(props.tags.round);
  const [initYear, initMonth, initDay] = parseDate(props.tags.date);
  const [year, setYear] = createSignal(initYear);
  const [month, setMonth] = createSignal(initMonth);
  const [day, setDay] = createSignal(initDay);
  const [result, setResult] = createSignal(props.tags.result);
  const [saving, setSaving] = createSignal(false);
  const [saveError, setSaveError] = createSignal<string | null>(null);

  function handleKeyDown(e: KeyboardEvent) {
    switch (e.key) {
      case 'Escape':
        e.preventDefault();
        if (!saving()) props.onCancel();
        break;
    }
  }

  onMount(() => {
    window.addEventListener('keydown', handleKeyDown);
    onCleanup(() => window.removeEventListener('keydown', handleKeyDown));
  });

  function parseElo(v: string): number | null {
    const t = v.trim();
    if (t === '') return null;
    const n = parseInt(t, 10);
    return Number.isFinite(n) ? n : null;
  }

  async function handleSave() {
    if (saving()) return;
    setSaving(true);
    setSaveError(null);
    const tags: GameTagsView = {
      white: white(),
      black: black(),
      white_elo: parseElo(whiteElo()),
      black_elo: parseElo(blackElo()),
      event: event(),
      site: site(),
      date: [year() || '????', month() || '??', day() || '??'].join('.'),
      round: round(),
      result: result(),
    };
    try {
      await props.onSave(tags);
      props.onSaved(tags);
      props.onCancel();
    } catch (e) {
      setSaveError(extractError(e).message);
    } finally {
      setSaving(false);
    }
  }

  return (
    <div class="save-game__overlay" onClick={() => { if (!saving()) props.onCancel(); }}>
      <div class="save-game" onClick={(e) => e.stopPropagation()}>
        <div class="save-game__header">
          <div class="save-game__title">Save game</div>
          <div class="save-game__info">
            <span class="save-game__info-item" title={props.dbPath}>DB: {props.dbPath}</span>
            {props.isNew
              ? <span class="save-game__info-item">New game</span>
              : <span class="save-game__info-item">Game #{props.gameId}</span>}
          </div>
        </div>
        <div class="save-game__body">
          <div class="save-game__row">
            <div class="save-game__field">
              <label class="save-game__label">White</label>
              <input
                class="save-game__input"
                value={white()}
                onInput={(e) => setWhite(e.currentTarget.value)}
              />
            </div>
            <div class="save-game__field save-game__field--fixed">
              <label class="save-game__label">Elo</label>
              <input
                class="save-game__input save-game__input--numeric"
                type="number"
                min="0"
                value={whiteElo()}
                onInput={(e) => setWhiteElo(e.currentTarget.value)}
              />
            </div>
          </div>
          <div class="save-game__row">
            <div class="save-game__field">
              <label class="save-game__label">Black</label>
              <input
                class="save-game__input"
                value={black()}
                onInput={(e) => setBlack(e.currentTarget.value)}
              />
            </div>
            <div class="save-game__field save-game__field--fixed">
              <label class="save-game__label">Elo</label>
              <input
                class="save-game__input save-game__input--numeric"
                type="number"
                min="0"
                value={blackElo()}
                onInput={(e) => setBlackElo(e.currentTarget.value)}
              />
            </div>
          </div>
          <div class="save-game__row">
            <div class="save-game__field">
              <label class="save-game__label">Event</label>
              <input
                class="save-game__input"
                value={event()}
                onInput={(e) => setEvent(e.currentTarget.value)}
              />
            </div>
            <div class="save-game__field">
              <label class="save-game__label">Site</label>
              <input
                class="save-game__input"
                value={site()}
                onInput={(e) => setSite(e.currentTarget.value)}
              />
            </div>
          </div>
          <div class="save-game__row">
            <div class="save-game__field save-game__field--round">
              <label class="save-game__label">Round</label>
              <input
                class="save-game__input"
                value={round()}
                onInput={(e) => setRound(e.currentTarget.value)}
              />
            </div>
            <div class="save-game__field save-game__field--fixed">
              <label class="save-game__label">Year</label>
              <input
                class="save-game__input save-game__input--date"
                type="number"
                min="0"
                max="9999"
                placeholder="????"
                value={year()}
                onInput={(e) => setYear(e.currentTarget.value)}
              />
            </div>
            <div class="save-game__field save-game__field--fixed">
              <label class="save-game__label">Month</label>
              <input
                class="save-game__input save-game__input--date"
                type="number"
                min="1"
                max="12"
                placeholder="??"
                value={month()}
                onInput={(e) => setMonth(e.currentTarget.value)}
              />
            </div>
            <div class="save-game__field save-game__field--fixed">
              <label class="save-game__label">Day</label>
              <input
                class="save-game__input save-game__input--date"
                type="number"
                min="1"
                max="31"
                placeholder="??"
                value={day()}
                onInput={(e) => setDay(e.currentTarget.value)}
              />
            </div>
            <div class="save-game__field save-game__field--fixed">
              <label class="save-game__label">Result</label>
              <SelectField
                options={['1-0', '0-1', '1/2-1/2', '*']}
                optionValue={(o) => o}
                optionLabel={(o) => o}
                value={result()}
                onChange={(v) => setResult(v ?? '')}
                class="save-game__select"
                ariaLabel="Result"
              />
            </div>
          </div>
          <Show when={saveError()}>
            <StatusMessage variant="danger" class="status-message--inline">{saveError()}</StatusMessage>
          </Show>
        </div>
        <div class="save-game__footer">
          <button class="save-game__button" onClick={props.onCancel} disabled={saving()}>
            Cancel
          </button>
          <button
            class="save-game__button save-game__button--primary"
            onClick={handleSave}
            disabled={saving()}
          >
            {saving() ? 'Saving...' : 'Save'}
          </button>
        </div>
      </div>
    </div>
  );
}
