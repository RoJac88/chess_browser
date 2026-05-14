import { For, Show } from 'solid-js';
import type { IngestReport } from '../commands';
import './ImportDialog.css';

interface ImportDialogProps {
  dbName: string;
  pgnFiles: { name: string }[];
  state: 'confirm' | 'importing' | 'result';
  result?: IngestReport[];
  error?: string;
  onConfirm: () => void;
  onClose: () => void;
}

export function ImportDialog(props: ImportDialogProps) {
  return (
    <div class="import-dialog__overlay" onClick={props.onClose}>
      <div class="import-dialog" onClick={(e) => e.stopPropagation()}>
        <Show when={props.state === 'confirm'}>
          <div class="import-dialog__body">
            <h2 class="import-dialog__title">Import PGN files</h2>
            <p class="import-dialog__text">
              Import {props.pgnFiles.length} PGN file(s) into <strong>{props.dbName}</strong>?
            </p>
            <div class="import-dialog__file-list">
              <For each={props.pgnFiles}>
                {(f) => <div class="import-dialog__file-item">{f.name}</div>}
              </For>
            </div>
          </div>
          <div class="import-dialog__footer">
            <button class="import-dialog__button import-dialog__button--cancel" onClick={props.onClose}>
              Cancel
            </button>
            <button class="import-dialog__button import-dialog__button--confirm" onClick={props.onConfirm}>
              Import
            </button>
          </div>
        </Show>

        <Show when={props.state === 'importing'}>
          <div class="import-dialog__body">
            <h2 class="import-dialog__title">Importing...</h2>
            <p class="import-dialog__text">
              Importing {props.pgnFiles.length} PGN file(s) into <strong>{props.dbName}</strong>...
            </p>
            <div class="import-dialog__spinner" />
          </div>
        </Show>

        <Show when={props.state === 'result'}>
          <div class="import-dialog__body">
            <h2 class="import-dialog__title">
              {props.error ? 'Import failed' : 'Import complete'}
            </h2>
            <Show when={props.error}>
              <p class="import-dialog__text import-dialog__text--error">{props.error}</p>
            </Show>
            <Show when={!props.error && props.result}>
              <For each={props.result}>
                {(r) => (
                  <div class="import-dialog__result-item">
                    <div class="import-dialog__result-file">{r.file}</div>
                    <div class="import-dialog__result-stats">
                      <span class="import-dialog__result-stat import-dialog__result-stat--added">
                        +{r.gamesAdded} added
                      </span>
                      <Show when={r.gamesSkipped > 0}>
                        <span class="import-dialog__result-stat import-dialog__result-stat--skipped">
                          {r.gamesSkipped} skipped
                        </span>
                      </Show>
                      <Show when={r.errors.length > 0}>
                        <span class="import-dialog__result-stat import-dialog__result-stat--errors">
                          {r.errors.length} error(s)
                        </span>
                      </Show>
                    </div>
                    <Show when={r.errors.length > 0}>
                      <ul class="import-dialog__error-list">
                        <For each={r.errors}>
                          {(err) => (
                            <li class="import-dialog__error-item">
                              Game {err[0]}: {err[1]}
                            </li>
                          )}
                        </For>
                      </ul>
                    </Show>
                  </div>
                )}
              </For>
            </Show>
          </div>
          <div class="import-dialog__footer">
            <button class="import-dialog__button import-dialog__button--confirm" onClick={props.onClose}>
              Close
            </button>
          </div>
        </Show>
      </div>
    </div>
  );
}
