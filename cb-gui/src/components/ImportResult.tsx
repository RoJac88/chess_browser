import { For, Show } from 'solid-js';
import type { IngestReport } from '../commands';
import { StatusMessage } from './ui/StatusMessage';

interface ImportResultProps {
  result?: IngestReport[];
  error?: string;
}

export function ImportResult(props: ImportResultProps) {
  return (
    <>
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
                  <span class="import-dialog__result-stat import-dialog__result-stat--added">+{r.gamesAdded} added</span>
                  <Show when={r.gamesRestored > 0}>
                    <span class="import-dialog__result-stat import-dialog__result-stat--added">{r.gamesRestored} restored</span>
                  </Show>
                  <Show when={r.gamesSkipped > 0}>
                    <span class="import-dialog__result-stat import-dialog__result-stat--skipped">{r.gamesSkipped} skipped</span>
                  </Show>
                  <Show when={r.errors.length > 0}>
                    <span class="import-dialog__result-stat import-dialog__result-stat--errors">{r.errors.length} error(s)</span>
                  </Show>
                </div>
              }>
                <StatusMessage variant="danger" class="status-message--inline">{r.error}</StatusMessage>
              </Show>
              <Show when={!r.error && r.errors.length > 0}>
                <ul class="import-dialog__error-list">
                  <For each={r.errors}>
                    {(err) => <li class="import-dialog__error-item">Game {err[0]}: {err[1]}</li>}
                  </For>
                </ul>
              </Show>
            </div>
          )}
        </For>
      </Show>
    </>
  );
}
