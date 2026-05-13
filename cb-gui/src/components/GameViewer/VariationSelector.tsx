import { createSignal, Show, For, onMount, onCleanup } from 'solid-js';
import type { AnnotatedMove } from '../../types';
import './VariationSelector.css';

interface VariationSelectorProps {
  moves: AnnotatedMove[];
  ply: number;
  onSelect: (variationIndex: number) => void;
  onCancel: () => void;
}

export function VariationSelector(props: VariationSelectorProps) {
  const [selectedIndex, setSelectedIndex] = createSignal(-1);

  const options = () => {
    const move = props.moves[props.ply];
    if (!move) return [];
    const opts = [{ san: move.san, uci: move.uci, comment: move.comment, isMainline: true }];
    for (const variation of move.variations) {
      if (variation.length > 0) {
        opts.push({
          san: variation[0].san,
          uci: variation[0].uci,
          comment: variation[0].comment,
          isMainline: false,
        });
      }
    }
    return opts;
  };

  function confirm() {
    props.onSelect(selectedIndex() === 0 ? -1 : selectedIndex() - 1);
  }

  function handleKeyDown(e: KeyboardEvent) {
    const opts = options();
    switch (e.key) {
      case 'ArrowUp':
      case 'j':
        e.preventDefault();
        setSelectedIndex(prev => Math.max(0, prev - 1));
        break;
      case 'ArrowDown':
      case 'k':
        e.preventDefault();
        setSelectedIndex(prev => Math.min(opts.length - 1, prev + 1));
        break;
      case 'ArrowRight':
      case 'Enter':
        e.preventDefault();
        confirm();
        break;
      case 'ArrowLeft':
      case 'Escape':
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
    <div class="variation-selector__overlay" onClick={props.onCancel}>
      <div class="variation-selector" onClick={(e) => e.stopPropagation()}>
        <div class="variation-selector__title">Select continuation</div>
        <For each={options()}>
          {(opt, i) => (
            <div
              class="variation-selector__option"
              classList={{ 'variation-selector__option--selected': i() === selectedIndex() }}
              onClick={() => { setSelectedIndex(i()); confirm(); }}
            >
              <span class="variation-selector__marker">
                {i() === selectedIndex() ? '\u25CF' : '\u25CB'}
              </span>
              <span class="variation-selector__san">{opt.san}</span>
              <span class="variation-selector__label">
                {opt.isMainline ? '(mainline)' : '(variation)'}
              </span>
              <Show when={opt.comment}>
                <span class="variation-selector__comment">{opt.comment}</span>
              </Show>
            </div>
          )}
        </For>
      </div>
    </div>
  );
}
