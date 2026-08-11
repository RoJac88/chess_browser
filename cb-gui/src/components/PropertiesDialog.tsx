import { createSignal, Show, For, onMount, onCleanup } from 'solid-js';
import type { FileProperties } from '../types';
import { getFileProperties, extractError } from '../commands';
import { StatusMessage } from './ui/StatusMessage';
import './PropertiesDialog.css';

interface PropertiesDialogProps {
  path: string;
  name: string;
  onClose: () => void;
}

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  const units = ['KB', 'MB', 'GB', 'TB'];
  let value = bytes;
  let unit = -1;
  do {
    value /= 1024;
    unit += 1;
  } while (value >= 1024 && unit < units.length - 1);
  return `${value.toFixed(1)} ${units[unit]}`;
}

function formatDate(unixSecs: number): string {
  return new Date(unixSecs * 1000).toLocaleString();
}

export function PropertiesDialog(props: PropertiesDialogProps) {
  const [data, setData] = createSignal<FileProperties | null>(null);
  const [error, setError] = createSignal<string | null>(null);

  onMount(() => {
    const keyHandler = (e: KeyboardEvent) => {
      if (e.key === 'Escape') props.onClose();
    };
    document.addEventListener('keydown', keyHandler);
    onCleanup(() => document.removeEventListener('keydown', keyHandler));

    getFileProperties(props.path)
      .then(setData)
      .catch((e) => setError(extractError(e).message));
  });

  const typeLabel = () => (data()?.entryType === 'database' ? 'Database' : 'PGN file');

  const createdAtLabel = () => {
    const d = data();
    if (!d) return '';
    return d.createdAt !== null ? formatDate(d.createdAt) : 'Unknown';
  };

  return (
    <div class="properties-dialog__overlay" onClick={props.onClose}>
      <div class="properties-dialog" onClick={(e) => e.stopPropagation()}>
        <div class="properties-dialog__body">
          <h2 class="properties-dialog__title">Properties</h2>
          <Show when={error()}>
            <StatusMessage variant="danger" class="status-message--inline">{error()}</StatusMessage>
          </Show>
          <Show when={!error() && !data()}>
            <div class="properties-dialog__spinner" />
          </Show>
          <Show when={data()}>
            {(p) => (
              <>
                <div class="properties-dialog__rows">
                  <div class="properties-dialog__row">
                    <span class="properties-dialog__row-label">Name</span>
                    <span class="properties-dialog__row-value">{p().name}</span>
                  </div>
                  <div class="properties-dialog__row">
                    <span class="properties-dialog__row-label">Type</span>
                    <span class="properties-dialog__row-value">{typeLabel()}</span>
                  </div>
                  <div class="properties-dialog__row">
                    <span class="properties-dialog__row-label">Games</span>
                    <span class="properties-dialog__row-value">{p().gameCount.toLocaleString()}</span>
                  </div>
                  <div class="properties-dialog__row">
                    <span class="properties-dialog__row-label">Created</span>
                    <span class="properties-dialog__row-value">{createdAtLabel()}</span>
                  </div>
                  <div class="properties-dialog__row">
                    <span class="properties-dialog__row-label">Size on disk</span>
                    <span class="properties-dialog__row-value">{formatBytes(p().sizeBytes)}</span>
                  </div>
                </div>

                <Show when={p().entryType === 'database'}>
                  <Show when={p().importedFiles.length > 0}>
                    <h3 class="properties-dialog__section-title">Imported files</h3>
                    <div class="properties-dialog__table">
                      <For each={p().importedFiles}>
                        {(f) => (
                          <div class="properties-dialog__table-row">
                            <span class="properties-dialog__table-name" title={f.path}>{f.name}</span>
                            <span class="properties-dialog__table-size">
                              {f.exists && f.sizeBytes !== null
                                ? formatBytes(f.sizeBytes)
                                : 'missing'}
                            </span>
                          </div>
                        )}
                      </For>
                    </div>
                  </Show>

                  <Show when={p().indexes.length > 0}>
                    <h3 class="properties-dialog__section-title">Indexes</h3>
                    <div class="properties-dialog__table">
                      <For each={p().indexes}>
                        {(i) => (
                          <div class="properties-dialog__table-row">
                            <span class="properties-dialog__table-name">{i.name}</span>
                            <span class="properties-dialog__table-size">{formatBytes(i.sizeBytes)}</span>
                          </div>
                        )}
                      </For>
                    </div>
                  </Show>
                </Show>
              </>
            )}
          </Show>
        </div>
        <div class="properties-dialog__footer">
          <button class="properties-dialog__button" onClick={props.onClose}>
            Close
          </button>
        </div>
      </div>
    </div>
  );
}
