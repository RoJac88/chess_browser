import { Show } from 'solid-js';
import type { GameTransferPayload, GameTransferDestination } from '../gameTransfer';
import type { GameTransferReport } from '../commands';
import { Modal } from './ui/Modal';
import { Button } from './ui/Button';

interface GameTransferDialogProps {
  source: GameTransferPayload;
  destination: GameTransferDestination;
  state: 'confirm' | 'importing' | 'result';
  report?: GameTransferReport | null;
  error?: string | null;
  onConfirm: () => void;
  onClose: () => void;
}

export function GameTransferDialog(props: GameTransferDialogProps) {
  const count = () => props.source.count;
  return (
    <Modal onClose={props.onClose} busy={props.state === 'importing'} ariaLabel="Copy games">
      <Show when={props.state === 'confirm'}>
        <div class="dialog__body">
          <h2 class="dialog__title">Copy games</h2>
          <p class="dialog__text">
            Copy <strong>{count()}</strong> game{count() !== 1 ? 's' : ''} from <strong>{props.source.sourceName}</strong> to <strong>{props.destination.name}</strong>?
          </p>
        </div>
        <div class="dialog__footer">
          <Button variant="cancel" onClick={props.onClose}>Cancel</Button>
          <Button variant="primary" onClick={props.onConfirm}>Copy</Button>
        </div>
      </Show>
      <Show when={props.state === 'importing'}>
        <div class="dialog__body">
          <h2 class="dialog__title">Copying games...</h2>
          <p class="dialog__text">Copying <strong>{count()}</strong> game{count() !== 1 ? 's' : ''} to <strong>{props.destination.name}</strong>...</p>
          <div class="spinner" />
        </div>
      </Show>
      <Show when={props.state === 'result'}>
        <div class="dialog__body">
          <h2 class="dialog__title">{props.error ? 'Copy failed' : 'Copy complete'}</h2>
          <Show when={props.error} fallback={
            <p class="dialog__text">
              {props.report?.gamesAdded ?? 0} added
              <Show when={(props.report?.gamesRestored ?? 0) > 0}>; {props.report?.gamesRestored} restored</Show>
              <Show when={(props.report?.gamesSkipped ?? 0) > 0}>; {props.report?.gamesSkipped} skipped</Show>
            </p>
          }>
            <p class="dialog__text">{props.error}</p>
          </Show>
        </div>
        <div class="dialog__footer">
          <Button variant="primary" onClick={props.onClose}>Close</Button>
        </div>
      </Show>
    </Modal>
  );
}
