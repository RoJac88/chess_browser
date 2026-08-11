import { Show } from 'solid-js';
import './ConfirmClearDialog.css';

interface ConfirmClearDialogProps {
  deleting: boolean;
  onConfirm: () => void;
  onClose: () => void;
}

export function ConfirmClearDialog(props: ConfirmClearDialogProps) {
  return (
    <div class="confirm-clear-dialog__overlay" onClick={props.deleting ? undefined : props.onClose}>
      <div class="confirm-clear-dialog" onClick={(e) => e.stopPropagation()}>
        <Show when={!props.deleting} fallback={
          <div class="confirm-clear-dialog__body">
            <h2 class="confirm-clear-dialog__title">Clearing...</h2>
            <p class="confirm-clear-dialog__text">Emptying the app scratch...</p>
            <div class="confirm-clear-dialog__spinner" />
          </div>
        }>
          <div class="confirm-clear-dialog__body">
            <h2 class="confirm-clear-dialog__title">Clear app scratch</h2>
            <p class="confirm-clear-dialog__text">
              This will permanently remove all games from the app scratch. This cannot be undone.
            </p>
          </div>
          <div class="confirm-clear-dialog__footer">
            <button
              class="confirm-clear-dialog__button confirm-clear-dialog__button--cancel"
              onClick={props.onClose}
            >
              Cancel
            </button>
            <button
              class="confirm-clear-dialog__button confirm-clear-dialog__button--confirm"
              onClick={props.onConfirm}
            >
              Clear
            </button>
          </div>
        </Show>
      </div>
    </div>
  );
}
