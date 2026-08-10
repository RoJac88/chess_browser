import { Show } from 'solid-js';
import './ConfirmDeleteDialog.css';

interface ConfirmDeleteDialogProps {
  count: number;
  dbName: string;
  deleting: boolean;
  onConfirm: () => void;
  onClose: () => void;
}

export function ConfirmDeleteDialog(props: ConfirmDeleteDialogProps) {
  return (
    <div class="confirm-delete-dialog__overlay" onClick={props.deleting ? undefined : props.onClose}>
      <div class="confirm-delete-dialog" onClick={(e) => e.stopPropagation()}>
        <Show when={!props.deleting} fallback={
          <div class="confirm-delete-dialog__body">
            <h2 class="confirm-delete-dialog__title">Deleting...</h2>
            <p class="confirm-delete-dialog__text">
              Removing <strong>{props.count}</strong> game{props.count !== 1 ? 's' : ''} from{' '}
              <strong>{props.dbName}</strong>...
            </p>
            <div class="confirm-delete-dialog__spinner" />
          </div>
        }>
          <div class="confirm-delete-dialog__body">
            <h2 class="confirm-delete-dialog__title">Delete games</h2>
            <p class="confirm-delete-dialog__text">
              Delete <strong>{props.count}</strong> game{props.count !== 1 ? 's' : ''} from{' '}
              <strong>{props.dbName}</strong>? This permanently removes them from the PGN file and
              cannot be undone.
            </p>
          </div>
          <div class="confirm-delete-dialog__footer">
            <button
              class="confirm-delete-dialog__button confirm-delete-dialog__button--cancel"
              onClick={props.onClose}
            >
              Cancel
            </button>
            <button
              class="confirm-delete-dialog__button confirm-delete-dialog__button--confirm"
              onClick={props.onConfirm}
            >
              Delete
            </button>
          </div>
        </Show>
      </div>
    </div>
  );
}
