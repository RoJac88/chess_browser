import { createSignal } from 'solid-js';
import { Button } from '@kobalte/core/button';
import { TextField } from '@kobalte/core/text-field';
import type { GameRecord } from '../../types';
import { SelectField } from '../ui/SelectField';
import './EditPanel.css';

interface EditPanelProps {
  selectedGames: GameRecord[];
  onSave: (updates: Partial<GameRecord>) => void;
  onClose: () => void;
}

type FieldEntry = {
  key: keyof GameRecord;
  label: string;
  type: 'text' | 'number' | 'select';
  options?: string[];
};

const FIELDS: FieldEntry[] = [
  { key: 'white', label: 'White', type: 'text' },
  { key: 'black', label: 'Black', type: 'text' },
  { key: 'white_elo', label: 'White Elo', type: 'number' },
  { key: 'black_elo', label: 'Black Elo', type: 'number' },
  { key: 'event', label: 'Event', type: 'text' },
  { key: 'site', label: 'Site', type: 'text' },
  { key: 'round', label: 'Round', type: 'number' },
  { key: 'date', label: 'Date', type: 'text' },
  { key: 'result', label: 'Result', type: 'select', options: ['1-0', '0-1', '1/2-1/2', '*'] },
];

function initValue(games: GameRecord[], key: keyof GameRecord): string {
  if (games.length === 0) return '';
  const vals = games.map((g) => g[key]);
  const strVals = vals.map((v) => (v != null ? String(v) : ''));
  const unique = new Set(strVals);
  if (unique.size === 1) return strVals[0];
  return '';
}

function isMixed(games: GameRecord[], key: keyof GameRecord): boolean {
  if (games.length <= 1) return false;
  const vals = games.map((g) => g[key]);
  const strVals = vals.map((v) => (v != null ? String(v) : ''));
  return new Set(strVals).size > 1;
}

export function EditPanel(props: EditPanelProps) {
  const [touched, setTouched] = createSignal(new Set<keyof GameRecord>());

  const initValues = () => {
    const map: Record<string, string> = {};
    for (const f of FIELDS) {
      map[f.key] = initValue(props.selectedGames, f.key);
    }
    return map;
  };

  const [values, setValues] = createSignal<Record<string, string>>(initValues());

  const handleChange = (key: keyof GameRecord, value: string) => {
    setValues((prev) => ({ ...prev, [key]: value }));
    setTouched((prev) => new Set(prev).add(key));
  };

  const handleSave = () => {
    const updates: Partial<GameRecord> = {};
    for (const key of touched()) {
      const raw = values()[key];
      if (raw === '' && isMixed(props.selectedGames, key)) {
        continue;
      }
      if (key === 'white_elo' || key === 'black_elo') {
        (updates as Record<string, unknown>)[key] = raw ? Number(raw) : null;
      } else {
        (updates as Record<string, string>)[key] = raw;
      }
    }
    props.onSave(updates);
  };

  const handleNumChange = (key: keyof GameRecord, raw: string) => {
    handleChange(key, raw.replace(/[^0-9]/g, ''));
  };

  const count = props.selectedGames.length;
  const header = count === 1 ? 'Edit 1 game' : `Edit ${count} games`;

  return (
    <div class="edit-panel">
      <div class="edit-panel__backdrop" />
      <div class="edit-panel__content">
        <div class="edit-panel__header">
          <span class="edit-panel__title">{header}</span>
          <Button class="edit-panel__close" onClick={props.onClose}>X</Button>
        </div>
        <div class="edit-panel__body">
          {FIELDS.map((field) => {
            const mixed = isMixed(props.selectedGames, field.key);
            return (
              <div class="edit-panel__field">
                <label class="edit-panel__label">{field.label}</label>
                {field.type === 'select' ? (
                  <SelectField
                    options={field.options!}
                    optionValue={(o) => o}
                    optionLabel={(o) => o}
                    placeholder={mixed ? '(multiple)' : ''}
                    value={values()[field.key] ?? null}
                    onChange={(v) => handleChange(field.key, v ?? '')}
                    ariaLabel={field.label}
                  />
                ) : (
                  <TextField
                    class="edit-panel__text-field"
                    value={values()[field.key] ?? ''}
                    onChange={(v) =>
                      field.type === 'number'
                        ? handleNumChange(field.key, v)
                        : handleChange(field.key, v)
                    }
                  >
                    <TextField.Input
                      class="edit-panel__input"
                      placeholder={mixed ? '(multiple)' : ''}
                    />
                  </TextField>
                )}
              </div>
            );
          })}
        </div>
        <div class="edit-panel__footer">
          <Button class="edit-panel__save" onClick={handleSave}>Save</Button>
          <Button class="edit-panel__cancel" onClick={props.onClose}>Cancel</Button>
        </div>
      </div>
    </div>
  );
}
