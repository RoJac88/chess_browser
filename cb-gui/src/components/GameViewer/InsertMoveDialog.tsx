import { Modal } from '../ui/Modal';
import './InsertMoveDialog.css';

interface InsertMoveDialogProps {
  uci: string;
  canInsertVariation: boolean;
  onInsertAsMainline: () => void;
  onInsertAsVariation: () => void;
  onCancel: () => void;
}

export function InsertMoveDialog(props: InsertMoveDialogProps) {
  return (
    <Modal onClose={props.onCancel} class="insert-move" ariaLabel="Insert move">
      <div class="insert-move__title">Insert move: {props.uci.substring(0, 2)}-{props.uci.substring(2, 4)}</div>
      <div class="insert-move__options">
        <button
          class="insert-move__button"
          disabled={!props.canInsertVariation}
          title={props.canInsertVariation ? undefined : 'Maximum variation nesting depth reached'}
          onClick={props.onInsertAsVariation}
        >
          As new variation
        </button>
        <button class="insert-move__button insert-move__button--primary" onClick={props.onInsertAsMainline}>
          As mainline (replace)
        </button>
      </div>
      <button class="insert-move__cancel" onClick={props.onCancel}>Cancel</button>
    </Modal>
  );
}
