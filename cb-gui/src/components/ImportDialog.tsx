import { Show } from 'solid-js';
import type { IngestReport, ImportProgressDto } from '../commands';
import { StatusMessage } from './ui/StatusMessage';
import { ImportResult } from './ImportResult';
import { Modal } from './ui/Modal';
import { Button } from './ui/Button';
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
    <Modal onClose={props.onClose} busy={props.state === 'importing'} ariaLabel="Import PGN files">
      <Show when={props.state === 'confirm'}>
        <div class="dialog__body">
          <h2 class="dialog__title">Import PGN files</h2>
          <p class="dialog__text">
            Import <strong>{props.pgnFiles.length}</strong> PGN file{props.pgnFiles.length !== 1 ? 's' : ''} into <strong>{props.dbName}</strong>?
          </p>
        </div>
        <div class="dialog__footer">
          <Button variant="cancel" onClick={props.onClose}>
            Cancel
          </Button>
          <Button variant="primary" onClick={props.onConfirm}>
            Import
          </Button>
        </div>
      </Show>

      <Show when={props.state === 'importing'}>
        <div class="dialog__body">
          <h2 class="dialog__title">Importing...</h2>
          <Show when={props.progress} fallback={
            <p class="dialog__text">
              Importing <strong>{props.pgnFiles.length}</strong> PGN file{props.pgnFiles.length !== 1 ? 's' : ''} into <strong>{props.dbName}</strong>...
            </p>
          }>
            <p class="dialog__text">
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
          <div class="spinner" />
        </div>
      </Show>

      <Show when={props.state === 'result'}>
        <div class="dialog__body">
          <h2 class="dialog__title">
            {props.error ? 'Import failed' : 'Import complete'}
          </h2>
          <ImportResult result={props.result} error={props.error} />
        </div>
        <div class="dialog__footer">
          <Button variant="primary" onClick={props.onClose}>
            Close
          </Button>
        </div>
      </Show>
    </Modal>
  );
}
