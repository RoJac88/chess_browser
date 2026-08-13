import { createSignal } from 'solid-js';
import { Checkbox } from '@kobalte/core/checkbox';
import { ConfirmDialog } from '../ui/ConfirmDialog';
import './ClearAnnotationsDialog.css';

interface ClearAnnotationsDialogProps {
  onConfirm: (selections: { nags: boolean; variations: boolean; comments: boolean }) => void;
  onCancel: () => void;
}

export function ClearAnnotationsDialog(props: ClearAnnotationsDialogProps) {
  const [nags, setNags] = createSignal(false);
  const [variations, setVariations] = createSignal(false);
  const [comments, setComments] = createSignal(false);

  const confirm = () => {
    props.onConfirm({ nags: nags(), variations: variations(), comments: comments() });
  };

  return (
    <ConfirmDialog
      title="Clear annotations"
      message="Select what to remove from all moves in the game."
      confirmLabel="Clear"
      danger
      confirmShortcut
      onConfirm={confirm}
      onClose={props.onCancel}
    >
      <div class="clear-annotations-dialog__checkboxes">
        <Checkbox class="clear-annotations-dialog__checkbox" checked={nags()} onChange={setNags}>
          <Checkbox.Input class="clear-annotations-dialog__checkbox-input" />
          <Checkbox.Control class="clear-annotations-dialog__checkbox-control">
            <Checkbox.Indicator class="clear-annotations-dialog__checkbox-indicator">
              ✓
            </Checkbox.Indicator>
          </Checkbox.Control>
          <Checkbox.Label class="clear-annotations-dialog__checkbox-label">
            NAGs (!, ?, !!, etc.)
          </Checkbox.Label>
        </Checkbox>
        <Checkbox class="clear-annotations-dialog__checkbox" checked={variations()} onChange={setVariations}>
          <Checkbox.Input class="clear-annotations-dialog__checkbox-input" />
          <Checkbox.Control class="clear-annotations-dialog__checkbox-control">
            <Checkbox.Indicator class="clear-annotations-dialog__checkbox-indicator">
              ✓
            </Checkbox.Indicator>
          </Checkbox.Control>
          <Checkbox.Label class="clear-annotations-dialog__checkbox-label">
            Variations (keep main line only)
          </Checkbox.Label>
        </Checkbox>
        <Checkbox class="clear-annotations-dialog__checkbox" checked={comments()} onChange={setComments}>
          <Checkbox.Input class="clear-annotations-dialog__checkbox-input" />
          <Checkbox.Control class="clear-annotations-dialog__checkbox-control">
            <Checkbox.Indicator class="clear-annotations-dialog__checkbox-indicator">
              ✓
            </Checkbox.Indicator>
          </Checkbox.Control>
          <Checkbox.Label class="clear-annotations-dialog__checkbox-label">
            Comments
          </Checkbox.Label>
        </Checkbox>
      </div>
    </ConfirmDialog>
  );
}
