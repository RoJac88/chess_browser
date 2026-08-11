import { Show } from 'solid-js';
import './ClipboardSourceDialog.css';

export type ClipboardSource = 'system' | 'app' | 'both';

interface ClipboardSourceDialogProps {
  systemCount: number;
  appCount: number;
  pasting: boolean;
  onSelect: (source: ClipboardSource) => void;
  onClose: () => void;
}

export function ClipboardSourceDialog(props: ClipboardSourceDialogProps) {
  const systemLabel = () =>
    `System clipboard (${props.systemCount} game${props.systemCount !== 1 ? 's' : ''})`;
  const appLabel = () =>
    `App clipboard (${props.appCount} game${props.appCount !== 1 ? 's' : ''})`;
  const bothLabel = () =>
    `Both (${props.systemCount + props.appCount} games)`;

  return (
    <div
      class="clipboard-source-dialog__overlay"
      onClick={props.pasting ? undefined : props.onClose}
    >
      <div class="clipboard-source-dialog" onClick={(e) => e.stopPropagation()}>
        <Show when={!props.pasting} fallback={
          <div class="clipboard-source-dialog__body">
            <h2 class="clipboard-source-dialog__title">Pasting...</h2>
            <p class="clipboard-source-dialog__text">
              Importing games into the database...
            </p>
            <div class="clipboard-source-dialog__spinner" />
          </div>
        }>
          <div class="clipboard-source-dialog__body">
            <h2 class="clipboard-source-dialog__title">Choose a paste source</h2>
            <p class="clipboard-source-dialog__text">
              The system clipboard and the app clipboard each hold different games.
              Which would you like to paste?
            </p>
          </div>
          <div class="clipboard-source-dialog__options">
            <button
              class="clipboard-source-dialog__option"
              onClick={() => props.onSelect('system')}
            >
              <span class="clipboard-source-dialog__option-title">{systemLabel()}</span>
              <span class="clipboard-source-dialog__option-detail">
                Contents copied to the OS clipboard (e.g. in another window)
              </span>
            </button>
            <button
              class="clipboard-source-dialog__option"
              onClick={() => props.onSelect('app')}
            >
              <span class="clipboard-source-dialog__option-title">{appLabel()}</span>
              <span class="clipboard-source-dialog__option-detail">
                Games copied in this app that the OS clipboard could not hold
              </span>
            </button>
            <button
              class="clipboard-source-dialog__option"
              onClick={() => props.onSelect('both')}
            >
              <span class="clipboard-source-dialog__option-title">{bothLabel()}</span>
              <span class="clipboard-source-dialog__option-detail">
                Paste both, merging the games in one go
              </span>
            </button>
          </div>
          <div class="clipboard-source-dialog__footer">
            <button
              class="clipboard-source-dialog__button clipboard-source-dialog__button--cancel"
              onClick={props.onClose}
            >
              Cancel
            </button>
          </div>
        </Show>
      </div>
    </div>
  );
}
