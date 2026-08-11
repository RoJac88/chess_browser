import { For, Show } from 'solid-js';
import type { IngestReport, ImportProgressDto } from '../commands';
import { StatusMessage } from './ui/StatusMessage';
import './ImportDialog.css';

interface ImportDialogProps {
  dbName: string;
  pgnFiles: { name: string }[];
  state: 'confirm' | 'importing' | 'result';
  result?: IngestReport[];
  error?: string;
  progress?: ImportProgressDto;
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
              Import <strong>{props.pgnFiles.length}</strong> PGN file{props.pgnFiles.length !== 1 ? 's' : ''} into <strong>{props.dbName}</strong>?
            </p>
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
            <Show when={props.progress} fallback={
              <p class="import-dialog__text">
                Importing <strong>{props.pgnFiles.length}</strong> PGN file{props.pgnFiles.length !== 1 ? 's' : ''} into <strong>{props.dbName}</strong>...
              </p>
            }>
              <p class="import-dialog__text">
                Importing file <strong>{props.progress!.index + 1}</strong> of <strong>{props.progress!.total}</strong> — {props.progress!.file}
              </p>
              <div class="import-dialog__progress-track">
                <div
                  class="import-dialog__progress-fill"
                  style={{ width: `${(((props.progress!.done ? props.progress!.index + 1 : props.progress!.index) / props.progress!.total) * 100)}%` }}
                />
              </div>
              <Show when={props.progress!.error}>
                <StatusMessage variant="danger" class="status-message--inline">{props.progress!.error}</StatusMessage>
              </Show>
              <Show when={!props.progress!.error && props.progress!.errors.length > 0}>
                <StatusMessage variant="danger" class="status-message--inline">
                  {props.progress!.errors.length} error(s) so far
                </StatusMessage>
              </Show>
            </Show>
            <div class="import-dialog__spinner" />
          </div>
        </Show>

        <Show when={props.state === 'result'}>
          <div class="import-dialog__body">
            <h2 class="import-dialog__title">
              {props.error ? 'Import failed' : 'Import complete'}
            </h2>
            <Show when={props.error}>
              <StatusMessage variant="danger" class="status-message--inline">{props.error}</StatusMessage>
            </Show>
            <Show when={!props.error && props.result}>
              <For each={props.result}>
                {(r) => (
                  <div class="import-dialog__result-item">
                    <div class="import-dialog__result-file">{r.file}</div>
                    <Show when={r.error} fallback={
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
                    }>
                      <StatusMessage variant="danger" class="status-message--inline">{r.error}</StatusMessage>
                    </Show>
                    <Show when={!r.error && r.errors.length > 0}>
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
