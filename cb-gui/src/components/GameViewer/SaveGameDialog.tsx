import { createSignal, Show } from 'solid-js';
import type { GameTagsView } from '../../types';
import { GAME_RESULTS } from '../../types';
import { extractError } from '../../commands';
import { StatusMessage } from '../ui/StatusMessage';
import { SelectField } from '../ui/SelectField';
import { Modal } from '../ui/Modal';
import { Button } from '../ui/Button';
import { FormField } from '../ui/FormField';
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
    <Modal onClose={props.onCancel} busy={saving()} wide ariaLabel="Save game">
      <div class="save-game__header">
        <h2 class="dialog__title">Save game</h2>
        <div class="save-game__info">
          <span class="save-game__info-item" title={props.dbPath}>DB: {props.dbPath}</span>
          {props.isNew
            ? <span class="save-game__info-item">New game</span>
            : <span class="save-game__info-item">Game #{props.gameId}</span>}
        </div>
      </div>
      <div class="dialog__body">
        <div class="form-row">
          <FormField label="White">
            <input
              class="text-input"
              value={white()}
              onInput={(e) => setWhite(e.currentTarget.value)}
            />
          </FormField>
          <FormField label="Elo" class="form-field--fixed">
            <input
              class="text-input text-input--numeric"
              type="number"
              min="0"
              value={whiteElo()}
              onInput={(e) => setWhiteElo(e.currentTarget.value)}
            />
          </FormField>
        </div>
        <div class="form-row">
          <FormField label="Black">
            <input
              class="text-input"
              value={black()}
              onInput={(e) => setBlack(e.currentTarget.value)}
            />
          </FormField>
          <FormField label="Elo" class="form-field--fixed">
            <input
              class="text-input text-input--numeric"
              type="number"
              min="0"
              value={blackElo()}
              onInput={(e) => setBlackElo(e.currentTarget.value)}
            />
          </FormField>
        </div>
        <div class="form-row">
          <FormField label="Event">
            <input
              class="text-input"
              value={event()}
              onInput={(e) => setEvent(e.currentTarget.value)}
            />
          </FormField>
          <FormField label="Site">
            <input
              class="text-input"
              value={site()}
              onInput={(e) => setSite(e.currentTarget.value)}
            />
          </FormField>
        </div>
        <div class="form-row">
          <FormField label="Round" class="form-field--round">
            <input
              class="text-input"
              value={round()}
              onInput={(e) => setRound(e.currentTarget.value)}
            />
          </FormField>
          <FormField label="Year" class="form-field--fixed">
            <input
              class="text-input text-input--date"
              type="number"
              min="0"
              max="9999"
              placeholder="????"
              value={year()}
              onInput={(e) => setYear(e.currentTarget.value)}
            />
          </FormField>
          <FormField label="Month" class="form-field--fixed">
            <input
              class="text-input text-input--date"
              type="number"
              min="1"
              max="12"
              placeholder="??"
              value={month()}
              onInput={(e) => setMonth(e.currentTarget.value)}
            />
          </FormField>
          <FormField label="Day" class="form-field--fixed">
            <input
              class="text-input text-input--date"
              type="number"
              min="1"
              max="31"
              placeholder="??"
              value={day()}
              onInput={(e) => setDay(e.currentTarget.value)}
            />
          </FormField>
          <FormField label="Result" class="form-field--fixed">
            <SelectField
              options={[...GAME_RESULTS]}
              optionValue={(o) => o}
              optionLabel={(o) => o}
              value={result()}
              onChange={(v) => setResult(v ?? '')}
              class="save-game__select"
              ariaLabel="Result"
            />
          </FormField>
        </div>
        <Show when={saveError()}>
          <StatusMessage variant="danger" class="status-message--inline">{saveError()}</StatusMessage>
        </Show>
      </div>
      <div class="dialog__footer">
        <Button variant="cancel" onClick={props.onCancel} disabled={saving()}>
          Cancel
        </Button>
        <Button variant="primary" onClick={handleSave} disabled={saving()}>
          {saving() ? 'Saving...' : 'Save'}
        </Button>
      </div>
    </Modal>
  );
}
