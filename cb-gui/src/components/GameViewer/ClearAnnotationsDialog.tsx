import { createSignal, onMount, onCleanup } from 'solid-js';
import { Checkbox } from '@kobalte/core/checkbox';
import './ClearAnnotationsDialog.css';

interface ClearAnnotationsDialogProps {
  onConfirm: (selections: { nags: boolean; variations: boolean; comments: boolean }) => void;
  onCancel: () => void;
}

export function ClearAnnotationsDialog(props: ClearAnnotationsDialogProps) {
  const [nags, setNags] = createSignal(false);
  const [variations, setVariations] = createSignal(false);
  const [comments, setComments] = createSignal(false);

  function handleKeyDown(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.preventDefault();
      props.onCancel();
    } else if (e.key === 'Enter' && (e.ctrlKey || e.metaKey)) {
      e.preventDefault();
      confirm();
    }
  }

  function confirm() {
    props.onConfirm({ nags: nags(), variations: variations(), comments: comments() });
  }

  onMount(() => {
    window.addEventListener('keydown', handleKeyDown);
    onCleanup(() => window.removeEventListener('keydown', handleKeyDown));
  });

  return (
    <div class="clear-annotations-dialog__overlay" onClick={props.onCancel}>
      <div class="clear-annotations-dialog" onClick={(e) => e.stopPropagation()}>
        <div class="clear-annotations-dialog__body">
          <h2 class="clear-annotations-dialog__title">Clear annotations</h2>
          <p class="clear-annotations-dialog__text">
            Select what to remove from all moves in the game.
          </p>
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
        </div>
        <div class="clear-annotations-dialog__footer">
          <button
            class="clear-annotations-dialog__button clear-annotations-dialog__button--cancel"
            onClick={props.onCancel}
          >
            Cancel
          </button>
          <button
            class="clear-annotations-dialog__button clear-annotations-dialog__button--confirm"
            onClick={confirm}
          >
            Clear
          </button>
        </div>
      </div>
    </div>
  );
}
