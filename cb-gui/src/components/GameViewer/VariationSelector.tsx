import { createSignal, Show, For, onMount, onCleanup } from 'solid-js';
import type { GameTreeNode } from '../../types';
import { Modal } from '../ui/Modal';
import './VariationSelector.css';

interface VariationSelectorProps {
  children: GameTreeNode[];
  onSelect: (childIndex: number) => void;
  onCancel: () => void;
}

export function VariationSelector(props: VariationSelectorProps) {
  const [selectedIndex, setSelectedIndex] = createSignal(-1);

  const options = () => props.children;

  function confirm() {
    props.onSelect(selectedIndex());
  }

  function handleKeyDown(e: KeyboardEvent) {
    const opts = options();
    switch (e.key) {
      case 'ArrowUp':
      case 'k':
        e.preventDefault();
        setSelectedIndex((prev) => Math.max(0, prev - 1));
        break;
      case 'ArrowDown':
      case 'j':
        e.preventDefault();
        setSelectedIndex((prev) => Math.min(opts.length - 1, prev + 1));
        break;
      case 'ArrowRight':
      case 'Enter':
        e.preventDefault();
        confirm();
        break;
      case 'ArrowLeft':
        e.preventDefault();
        props.onCancel();
        break;
    }
  }

  onMount(() => {
    setSelectedIndex(0);
    window.addEventListener('keydown', handleKeyDown);
    onCleanup(() => window.removeEventListener('keydown', handleKeyDown));
  });

  return (
    <Modal onClose={props.onCancel} class="variation-selector" ariaLabel="Select continuation">
      <div class="variation-selector__title">Select continuation</div>
      <For each={options()}>
        {(child, i) => (
          <div
            class="variation-selector__option"
            classList={{
              'variation-selector__option--selected': i() === selectedIndex(),
            }}
            onClick={() => {
              setSelectedIndex(i());
              confirm();
            }}
          >
            <span class="variation-selector__marker">
              {i() === selectedIndex() ? '\u25CF' : '\u25CB'}
            </span>
            <span class="variation-selector__san">{child.san}</span>
            <span class="variation-selector__label">
              {i() === 0 ? '(mainline)' : '(variation)'}
            </span>
            <Show when={child.comment}>
              <span class="variation-selector__comment">{child.comment}</span>
            </Show>
          </div>
        )}
      </For>
    </Modal>
  );
}
