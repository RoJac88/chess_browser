import { FaSolidFloppyDisk } from 'solid-icons/fa';
import { FaSolidArrowRotateLeft } from 'solid-icons/fa';
import { FaSolidArrowRotateRight } from 'solid-icons/fa';
import { FaRegularCopy } from 'solid-icons/fa';
import { FaSolidPaste } from 'solid-icons/fa';
import { FaSolidEraser } from 'solid-icons/fa';
import './GameToolbar.css';

interface GameToolbarProps {
  onSave: () => void;
  onUndo: () => void;
  onRedo: () => void;
  canUndo: boolean;
  canRedo: boolean;
  onCopyGame: () => void;
  onPasteGame: () => void;
}

export function GameToolbar(props: GameToolbarProps) {
  return (
    <div class="game-toolbar">
      <button class="game-toolbar__button" title="Save game" onClick={props.onSave}>
        <FaSolidFloppyDisk size={20} />
      </button>
      <button
        class="game-toolbar__button"
        classList={{ 'game-toolbar__button--disabled': !props.canUndo }}
        title="Undo (Ctrl+Z)"
        onClick={props.onUndo}
        disabled={!props.canUndo}
      >
        <FaSolidArrowRotateLeft size={20} />
      </button>
      <button
        class="game-toolbar__button"
        classList={{ 'game-toolbar__button--disabled': !props.canRedo }}
        title="Redo (Ctrl+Shift+Z)"
        onClick={props.onRedo}
        disabled={!props.canRedo}
      >
        <FaSolidArrowRotateRight size={20} />
      </button>
      <button class="game-toolbar__button" title="Copy game (Ctrl+C)" onClick={props.onCopyGame}>
        <FaRegularCopy size={20} />
      </button>
      <button class="game-toolbar__button" title="Paste game (Ctrl+V)" onClick={props.onPasteGame}>
        <FaSolidPaste size={20} />
      </button>
      <button class="game-toolbar__button game-toolbar__button--disabled" title="Clear annotations" disabled>
        <FaSolidEraser size={20} />
      </button>
    </div>
  );
}
