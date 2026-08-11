import { onMount, onCleanup } from 'solid-js';
import './PasteConflictDialog.css';

interface PasteConflictDialogProps {
  ply: number;
  bufferSan: string;
  pastedSan: string;
  canInsertVariation: boolean;
  onInsertAsMainline: () => void;
  onInsertAsVariation: () => void;
  onCancel: () => void;
}

function moveLabel(ply: number, san: string): string {
  const isWhite = ply % 2 === 0;
  const moveNumber = Math.floor(ply / 2) + 1;
  return isWhite ? `${moveNumber}. ${san}` : `${moveNumber}... ${san}`;
}

export function PasteConflictDialog(props: PasteConflictDialogProps) {
  function handleKeyDown(e: KeyboardEvent) {
    switch (e.key) {
      case 'Escape':
        e.preventDefault();
        props.onCancel();
        break;
    }
  }

  onMount(() => {
    window.addEventListener('keydown', handleKeyDown);
    onCleanup(() => window.removeEventListener('keydown', handleKeyDown));
  });

  return (
    <div class="paste-conflict__overlay" onClick={props.onCancel}>
      <div class="paste-conflict" onClick={(e) => e.stopPropagation()}>
        <div class="paste-conflict__title">The pasted game diverges here</div>
        <div class="paste-conflict__moves">
          <div class="paste-conflict__move">
            <span class="paste-conflict__move-label">Your game:</span>{' '}
            {moveLabel(props.ply, props.bufferSan)}
          </div>
          <div class="paste-conflict__move">
            <span class="paste-conflict__move-label">Pasted:</span>{' '}
            {moveLabel(props.ply, props.pastedSan)}
          </div>
        </div>
        <div class="paste-conflict__options">
          <button
            class="paste-conflict__button"
            disabled={!props.canInsertVariation}
            title={props.canInsertVariation ? undefined : 'Maximum variation nesting depth reached'}
            onClick={props.onInsertAsVariation}
          >
            As variation
            <span class="paste-conflict__button-hint">Keep your game; add the pasted moves as a variation</span>
          </button>
          <button
            class="paste-conflict__button paste-conflict__button--primary"
            onClick={props.onInsertAsMainline}
          >
            As mainline (replace)
            <span class="paste-conflict__button-hint">Continue your game with the pasted moves; current moves become a variation</span>
          </button>
        </div>
        <button class="paste-conflict__cancel" onClick={props.onCancel}>Cancel</button>
      </div>
    </div>
  );
}
