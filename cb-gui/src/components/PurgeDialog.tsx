import { Show } from 'solid-js';
import { StatusMessage } from './ui/StatusMessage';
import './PurgeDialog.css';

interface PurgeDialogProps {
  dbName: string;
  state: 'confirm' | 'purging';
  error: string | null;
  onConfirm: () => void;
  onClose: () => void;
}

export function PurgeDialog(props: PurgeDialogProps) {
  return (
    <div class="purge-dialog__overlay" onClick={props.state === 'purging' ? undefined : props.onClose}>
      <div class="purge-dialog" onClick={(e) => e.stopPropagation()}>
        <Show when={props.state === 'purging'} fallback={
          <div class="purge-dialog__body">
            <h2 class="purge-dialog__title">Remove deleted games</h2>
            <p class="purge-dialog__text">
              Permanently remove all soft-deleted games from{' '}
              <strong>{props.dbName}</strong>? This cannot be undone. Their game records and
              indexes are freed.
            </p>
            <Show when={props.error}>
              <StatusMessage variant="danger" class="status-message--inline">{props.error}</StatusMessage>
            </Show>
          </div>
        }>
          <div class="purge-dialog__body">
            <h2 class="purge-dialog__title">Removing deleted games...</h2>
            <p class="purge-dialog__text">
              Removing soft-deleted games from <strong>{props.dbName}</strong>...
            </p>
            <div class="purge-dialog__spinner" />
          </div>
        </Show>
        <Show when={props.state === 'confirm'}>
          <div class="purge-dialog__footer">
            <button
              class="purge-dialog__button purge-dialog__button--cancel"
              onClick={props.onClose}
            >
              Cancel
            </button>
            <button
              class="purge-dialog__button purge-dialog__button--confirm"
              onClick={props.onConfirm}
            >
              Remove
            </button>
          </div>
        </Show>
      </div>
    </div>
  );
}
